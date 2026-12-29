//! Hostile and damaged input: the scan must finish, without crashing and
//! without trusting declared sizes.

mod common;

use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use dicom_to_excel::dicom_read::{ReadError, read_header};
use dicom_to_excel::scan::{ScanResult, scan};

fn scan_folder(root: &Path) -> ScanResult {
    scan(root, &AtomicBool::new(false), &mut |_| {}).expect("not cancelled")
}

/// Preamble, magic, a transfer syntax and then whatever `body` holds.
fn dicom(syntax: &str, body: &[u8]) -> Vec<u8> {
    let mut uid = syntax.as_bytes().to_vec();
    if uid.len() % 2 == 1 {
        uid.push(0);
    }
    let mut bytes = vec![0u8; 128];
    bytes.extend_from_slice(b"DICM");
    bytes.extend_from_slice(&[0x02, 0x00, 0x10, 0x00, b'U', b'I']);
    bytes.extend_from_slice(&(uid.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&uid);
    bytes.extend_from_slice(body);
    bytes
}

/// An implicit VR little endian element header.
fn implicit(group: u16, element: u16, length: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&group.to_le_bytes());
    bytes.extend_from_slice(&element.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes
}

/// Small deterministic generator, so failures can be reproduced.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

#[test]
fn mutated_files_never_crash_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let started = Instant::now();

    for syntax in [
        common::EXPLICIT_LE,
        common::IMPLICIT_LE,
        common::DEFLATED,
        common::BIG_ENDIAN,
    ] {
        common::write_image(
            &path,
            &common::Image {
                syntax,
                ..common::Image::default()
            },
        );
        let original = std::fs::read(&path).unwrap();
        for _ in 0..1500 {
            let mut bytes = original.clone();
            match random.below(4) {
                // Flip a few bytes after the magic.
                0 | 1 => {
                    for _ in 0..=random.below(6) {
                        let at = 132 + random.below(bytes.len() - 132);
                        bytes[at] = random.next() as u8;
                    }
                }
                // Plant a huge length somewhere.
                2 => {
                    let at = 132 + random.below(bytes.len() - 136);
                    bytes[at..at + 4].copy_from_slice(&[0xF0, 0xFF, 0xFF, 0xFF]);
                }
                // Keep the preamble, replace the rest with noise.
                _ => {
                    bytes.truncate(132);
                    for _ in 0..random.below(600) {
                        bytes.push(random.next() as u8);
                    }
                }
            }
            std::fs::write(&path, &bytes).unwrap();
            // Any result is fine; a panic or an abort is not.
            let _ = read_header(&path);
        }
    }
    assert!(started.elapsed() < Duration::from_secs(120));
}

#[test]
fn a_huge_declared_length_is_rejected_without_allocating() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge");
    let mut body = implicit(0x0008, 0x103E, 0xFFFF_FF00);
    body.extend_from_slice(b"short");
    std::fs::write(&path, dicom(common::IMPLICIT_LE, &body)).unwrap();
    let error = read_header(&path).unwrap_err();
    assert!(
        matches!(&error, ReadError::Unreadable(m) if m.contains("more bytes than the file holds")),
        "{error:?}"
    );
}

/// A value that nobody needs may be skipped. If the file ends inside it, the
/// file is cut short all the same.
#[test]
fn a_cut_inside_an_unwanted_value_is_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cut");
    let mut body = implicit(0x0008, 0x0020, 8);
    body.extend_from_slice(b"20240131");
    // A private element of 500 bytes, of which 400 are there.
    body.extend_from_slice(&implicit(0x0009, 0x1010, 500));
    body.extend_from_slice(&[7; 400]);
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::none());
    encoder.write_all(&body).unwrap();
    let packed = encoder.finish().unwrap();
    for (what, file) in [
        ("plain", dicom(common::IMPLICIT_LE, &body)),
        ("deflated", dicom(common::DEFLATED, &packed)),
        (
            "deflated, cut",
            dicom(common::DEFLATED, &packed[..packed.len() - 100]),
        ),
    ] {
        std::fs::write(&path, file).unwrap();
        let header = read_header(&path).unwrap_or_else(|error| panic!("{what}: {error:?}"));
        let date = header.get(dicom_dictionary_std::tags::STUDY_DATE);
        assert_eq!((date, header.truncated), (Some("20240131"), true), "{what}");
    }
}

/// Just more than is read only to be thrown away.
const TOO_LARGE: usize = (16 << 20) + 2;

/// Such a value is passed over: what comes after it is read as from any other
/// file, and a file that ends inside it is cut short.
#[test]
fn a_value_too_large_to_read_for_nothing_is_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large");
    let element = |group, number, value: &[u8]| {
        let mut bytes = implicit(group, number, value.len() as u32);
        bytes.extend_from_slice(value);
        bytes
    };
    let large = element(0x0009, 0x1010, &vec![7; TOO_LARGE]);
    let mut body = element(0x0008, 0x0005, b"ISO_IR 100");
    body.extend(element(0x0008, 0x0020, b"20240131"));
    // A list with one such value in it, a delimiter that ends nothing, and a
    // second such value: where the file is cut.
    body.extend(element(0x0008, 0x1115, &element(0xFFFE, 0xE000, &large)));
    body.extend(implicit(0xFFFE, 0xE00D, 0));
    body.extend(&large);
    let cut = body.len() - TOO_LARGE / 2;
    body.extend(element(0x0018, 0x1030, b"Gamba gi\xF9 "));
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&body).unwrap();
    let packed = encoder.finish().unwrap();
    for (what, file, whole) in [
        ("plain", dicom(common::IMPLICIT_LE, &body), true),
        (
            "plain, cut",
            dicom(common::IMPLICIT_LE, &body[..cut]),
            false,
        ),
        ("deflated", dicom(common::DEFLATED, &packed), true),
        (
            "deflated, cut",
            dicom(common::DEFLATED, &packed[..packed.len() * 3 / 4]),
            false,
        ),
    ] {
        std::fs::write(&path, file).unwrap();
        let header = read_header(&path).unwrap_or_else(|error| panic!("{what}: {error:?}"));
        assert_eq!(
            (
                header.get(dicom_dictionary_std::tags::STUDY_DATE),
                header.get(dicom_dictionary_std::tags::PROTOCOL_NAME),
                header.truncated,
            ),
            (Some("20240131"), whole.then_some("Gamba gi\u{f9}"), !whole),
            "{what}"
        );
    }
}

#[test]
fn a_dose_report_is_read_past_a_value_too_large_to_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report");
    common::write_report(
        &path,
        &common::Report {
            doses: &[("1e-05", "101500")],
            ..common::Report::default()
        },
    );
    let mut bytes = std::fs::read(&path).unwrap();
    // The data set begins after the file meta group, whose length it states.
    let start = 144 + u32::from_le_bytes(bytes[140..144].try_into().unwrap()) as usize;
    let mut large = vec![0x09, 0x00, 0x10, 0x10, b'O', b'B', 0, 0];
    large.extend_from_slice(&(TOO_LARGE as u32).to_le_bytes());
    large.resize(large.len() + TOO_LARGE, 7);
    bytes.splice(start..start, large);
    std::fs::write(&path, bytes).unwrap();
    let report = dicom_to_excel::dose_report::read_dose_report(&path).unwrap();
    assert_eq!((report.doses.len(), report.truncated), (1, false));
}

#[test]
fn a_deflate_bomb_is_rejected_quickly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bomb");
    // One element claiming 2 GiB, followed by 64 MiB of zeros that deflate
    // to almost nothing.
    let data = implicit(0x0008, 0x103E, 0x8000_0000);
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&data).unwrap();
    encoder.write_all(&vec![0u8; 64 * 1024 * 1024]).unwrap();
    let compressed = encoder.finish().unwrap();
    std::fs::write(&path, dicom(common::DEFLATED, &compressed)).unwrap();

    let started = Instant::now();
    let result = read_header(&path);
    assert!(
        matches!(result, Err(ReadError::Unreadable(_))),
        "{result:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// Explicit VR data is explicit VR, even if a known tag is written as `UN`.
#[test]
fn an_unexpected_vr_on_the_first_element_does_not_derail_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("un");
    let mut body = vec![0x08, 0x00, 0x05, 0x00, b'U', b'N', 0, 0, 10, 0, 0, 0];
    body.extend_from_slice(b"ISO_IR 100");
    body.extend_from_slice(&[0x08, 0x00, 0x20, 0x00, b'D', b'A', 8, 0]);
    body.extend_from_slice(b"20240131");
    std::fs::write(&path, dicom(common::EXPLICIT_LE, &body)).unwrap();
    let header = read_header(&path).unwrap();
    assert_eq!(
        header.get(dicom_dictionary_std::tags::STUDY_DATE),
        Some("20240131")
    );
}

/// Some writers declare one encoding and produce the other.
#[test]
fn the_declared_vr_encoding_is_checked_against_the_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    for (real, declared) in [
        (common::IMPLICIT_LE, common::EXPLICIT_LE),
        (common::EXPLICIT_LE, common::IMPLICIT_LE),
    ] {
        common::write_image(
            &path,
            &common::Image {
                syntax: real,
                ..common::Image::default()
            },
        );
        let original = std::fs::read(&path).unwrap();
        // Rewrite only the transfer syntax in the file meta group.
        let at = original
            .windows(real.len())
            .position(|w| w == real.as_bytes())
            .unwrap();
        let mut bytes = original.clone();
        let padded = |uid: &str| {
            let mut v = uid.as_bytes().to_vec();
            v.resize(v.len() + v.len() % 2, 0);
            v
        };
        let (old, new) = (padded(real), padded(declared));
        bytes.splice(at..at + old.len(), new.iter().copied());
        bytes[at - 2..at].copy_from_slice(&(new.len() as u16).to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();

        let header = read_header(&path).unwrap();
        assert_eq!(
            header.get(dicom_dictionary_std::tags::STUDY_DATE),
            Some("20230115"),
            "real {real}, declared {declared}"
        );
    }
}

#[test]
fn deeply_nested_sequences_do_not_overflow_the_stack() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested");
    let mut body = Vec::new();
    for _ in 0..100_000 {
        body.extend(implicit(0x0008, 0x1115, u32::MAX)); // sequence
        body.extend(implicit(0xFFFE, 0xE000, u32::MAX)); // item
    }
    std::fs::write(&path, dicom(common::IMPLICIT_LE, &body)).unwrap();
    // Debug-build test threads have a small stack; recursion would abort here.
    let _ = read_header(&path);
}

#[test]
fn a_truncated_file_keeps_the_values_before_the_cut() {
    let dir = tempfile::tempdir().unwrap();
    let full = dir.path().join("full");
    common::write_image(&full, &common::Image::default());
    let bytes = std::fs::read(&full).unwrap();

    let cut = dir.path().join("in/cut");
    std::fs::create_dir(dir.path().join("in")).unwrap();
    // Cut inside the last value (StudyInstanceUID).
    std::fs::write(&cut, &bytes[..bytes.len() - 4]).unwrap();

    let header = read_header(&cut).unwrap();
    assert!(header.truncated);
    let result = scan_folder(&dir.path().join("in"));
    assert_eq!(result.report.truncated_files, 1);
    assert_eq!(result.records.len(), 1);
    assert_eq!(result.records[0].date, "15/01/2023");
    let daps = &result.records[0].daps_dgycm2;
    assert_eq!(daps.len(), 1);
    assert_eq!(daps[0].cell, "1.50e-05 Gy.m2");
}

#[test]
fn every_truncation_of_every_syntax_is_survivable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    for syntax in [
        common::EXPLICIT_LE,
        common::IMPLICIT_LE,
        common::DEFLATED,
        common::BIG_ENDIAN,
    ] {
        common::write_image(
            &path,
            &common::Image {
                syntax,
                ..common::Image::default()
            },
        );
        let bytes = std::fs::read(&path).unwrap();
        for length in 0..bytes.len() {
            std::fs::write(&path, &bytes[..length]).unwrap();
            if let Ok(header) = read_header(&path)
                && let Some(date) = header.get(dicom_dictionary_std::tags::STUDY_DATE)
            {
                // A value is reported complete or not at all.
                assert_eq!(date, "20230115", "{syntax} cut at {length}");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn links_special_files_and_odd_names() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("in");
    common::write_image(&root.join("a/one"), &common::Image::default());
    // A directory link back to the root would loop forever if followed.
    symlink(&root, root.join("a/loop")).unwrap();
    // A link to a file is read; a dangling one is ignored.
    symlink(root.join("a/one"), root.join("a/again")).unwrap();
    symlink("/nowhere", root.join("a/dangling")).unwrap();
    // Opening a FIFO for reading blocks until someone writes to it.
    let fifo = std::process::Command::new("mkfifo")
        .arg(root.join("a/pipe.dcm"))
        .status()
        .unwrap();
    assert!(fifo.success());
    // A file name that is not valid UTF-8 (old Latin-1 archives).
    let latin1 = OsStr::from_bytes(b"citt\xe0");
    // macOS refuses names that are not Unicode.
    let odd_name = std::fs::create_dir(root.join(latin1)).is_ok();
    if odd_name {
        common::write_image(
            &root.join(latin1).join("two"),
            &common::Image {
                study_uid: "1.9",
                ..common::Image::default()
            },
        );
    }

    let result = scan_folder(&root);
    assert_eq!(result.records.len(), 1 + usize::from(odd_name));
    assert_eq!(result.report.files_scanned, 2 + u64::from(odd_name));
    assert_eq!(result.report.unreadable_files, 0);
}

#[test]
fn cancelling_stops_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(dir.path());
    let cancel = AtomicBool::new(false);
    let mut seen = 0;
    let result = scan(dir.path(), &cancel, &mut |_| {
        seen += 1;
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    assert!(result.is_err());
    assert_eq!(seen, 1);
}
