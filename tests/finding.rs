//! Finding every recorded dose, and saying what may be missing or twice.

mod common;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use calamine::{Reader, Xlsx};
use common::{IMPLICIT_LE, Image, Report};
use dicom_core::Tag;
use dicom_to_excel::domain::{DapChoice, DapValues};
use dicom_to_excel::excel::build_workbook;
use dicom_to_excel::i18n::{ExcelLang, Lang, UiLang};
use dicom_to_excel::scan::{ScanResult, StudyRecord, scan};
use dicom_to_excel::summary::{Period, Selection};

const EXPOSURE_DOSES: Tag = Tag(0x0040, 0x030E);
const SOURCE_IMAGES: Tag = Tag(0x0008, 0x2112);
const REFERENCED_IMAGES: Tag = Tag(0x0008, 0x1140);

fn scanned(root: &Path) -> ScanResult {
    scan(root, &AtomicBool::new(false), &mut |_| {}).expect("scan")
}

/// The values an exam lists in automatic mode.
fn cells(record: &StudyRecord) -> Vec<&str> {
    record
        .daps(record.unit_for(DapChoice::Auto))
        .iter()
        .map(|dap| dap.cell.as_str())
        .collect()
}

/// `n` as a dose of `n`·10⁻⁵ Gy·m² is written.
fn gy(n: u32) -> String {
    format!("{n}.00e-05 Gy.m2")
}

/// The lines of the workbook's notes sheet.
fn notes(result: &ScanResult) -> Vec<String> {
    let records: Vec<&StudyRecord> = result.records.iter().collect();
    let selection = Selection {
        found: records.len(),
        ..Selection::default()
    };
    let bytes = build_workbook(
        &records,
        &result.report,
        ExcelLang(Lang::En),
        DapChoice::Auto,
        DapValues::All,
        Period::Month,
        &selection,
    )
    .expect("workbook");
    let mut workbook: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).expect("open");
    let notes = workbook.worksheet_range("Notes").expect("notes sheet");
    notes
        .rows()
        .filter_map(|row| row.first().map(ToString::to_string))
        .collect()
}

/// The one note holding `text`, or nothing.
fn note(result: &ScanResult, text: &str) -> Option<String> {
    let mut found = notes(result).into_iter().filter(|note| note.contains(text));
    let first = found.next();
    assert!(found.next().is_none(), "two notes hold {text:?}");
    first
}

fn warned(result: &ScanResult, text: &str) -> bool {
    result
        .report
        .warnings(UiLang(Lang::En), DapChoice::Auto)
        .iter()
        .any(|warning| warning.contains(text))
}

/// One exam of one image on a day of January 2024.
fn exam(root: &Path, day: u32, image: &Image) {
    let uid = format!("1.2.826.0.7.{day}");
    let date = format!("202401{day:02}");
    common::write_image(
        &root.join(format!("{day}/IM0001")),
        &Image {
            study_uid: &uid,
            date: &date,
            ..*image
        },
    );
}

#[test]
fn a_file_without_preamble_is_read_and_look_alikes_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let image = Image {
        dose: "2",
        ..Image::default()
    };
    common::write_bare(
        &dir.path().join("explicit"),
        &Image {
            sop_instance: "1.1",
            ..image
        },
    );
    common::write_bare(
        &dir.path().join("implicit"),
        &Image {
            study_uid: "1.2.826.0.1.9",
            syntax: IMPLICIT_LE,
            sop_instance: "1.2",
            date: "20240101",
            ..image
        },
    );
    // A whole file that lost its preamble and magic code, meta group and all.
    let whole = dir.path().join("whole");
    common::write_image(
        &whole,
        &Image {
            study_uid: "1.2.826.0.1.10",
            syntax: IMPLICIT_LE,
            sop_instance: "1.3",
            date: "20240102",
            ..image
        },
    );
    let headless = std::fs::read(&whole).unwrap().split_off(132);
    std::fs::remove_file(&whole).unwrap();
    std::fs::write(dir.path().join("headless"), headless).unwrap();
    // Starts like an element of group 0008 and is nothing of the sort.
    let mut junk = vec![0x08, 0x00, 0x05, 0x00, 0x0A, 0x00, 0x00, 0x00];
    junk.extend((0..400u32).map(|i| (i * 37 % 251) as u8));
    std::fs::write(dir.path().join("junk"), &junk).unwrap();
    // The same start, one well-formed element and no SOP class or instance.
    let mut nameless = vec![0x08, 0x00, 0x60, 0x00, b'C', b'S', 0x02, 0x00, b'D', b'X'];
    nameless.resize(200, 0);
    std::fs::write(dir.path().join("nameless"), &nameless).unwrap();
    std::fs::write(dir.path().join("database"), b"SQLite format 3\0".repeat(20)).unwrap();

    // The same for the meta group, followed by rubbish.
    let mut meta_junk = vec![0x02, 0x00, 0x00, 0x00, b'U', b'L', 0x04, 0x00, 0, 0, 0, 0];
    meta_junk.extend((0..400u32).map(|i| (i * 41 % 253) as u8));
    std::fs::write(dir.path().join("meta-junk"), &meta_junk).unwrap();

    let result = scanned(dir.path());
    assert_eq!(result.records.len(), 3);
    for record in &result.records {
        assert_eq!(cells(record), [gy(2)]);
    }
    assert_eq!(result.report.unreadable_files, 0);
    assert_eq!(result.report.truncated_files, 0);
    assert_eq!(result.report.skipped_non_xray, 0);
    // The nameless one is not taken for a file of some exam.
    assert_eq!(result.report.files_without_uid, 0);
    assert_eq!(result.report.studies_without_date, 0);
}

#[test]
fn a_dose_inside_a_list_is_used_only_when_the_usual_field_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let cases: &[(&str, &[(Tag, &str)])] = &[
        // 1: the usual field is empty, 2: it is zero.
        ("", &[(EXPOSURE_DOSES, "1")]),
        ("0", &[(EXPOSURE_DOSES, "2")]),
        // 3: the usual field wins.
        ("3", &[(EXPOSURE_DOSES, "9")]),
        // 4 and 5: the doses of other images are not this one's.
        ("", &[(SOURCE_IMAGES, "4")]),
        ("", &[(REFERENCED_IMAGES, "5")]),
        // 6: two that disagree are not one image's dose.
        ("", &[(EXPOSURE_DOSES, "6"), (EXPOSURE_DOSES, "7")]),
        // 7: two that agree are.
        ("", &[(EXPOSURE_DOSES, "7"), (EXPOSURE_DOSES, "7")]),
    ];
    for (day, (dose, nested)) in (1..).zip(cases) {
        exam(
            dir.path(),
            day,
            &Image {
                dose,
                nested,
                ..Image::default()
            },
        );
    }
    let result = scanned(dir.path());
    let listed: Vec<Vec<&str>> = result.records.iter().map(cells).collect();
    let (one, two, three, seven) = (gy(1), gy(2), gy(3), gy(7));
    assert_eq!(
        listed,
        [
            vec![one.as_str()],
            vec![two.as_str()],
            vec![three.as_str()],
            vec![],
            vec![],
            vec![],
            vec![seven.as_str()],
        ]
    );
    assert_eq!(result.report.nested_dose_studies, 3);
    assert!(warned(&result, "list inside the file: 3."));
    let inside = note(&result, "list inside the file").expect("a note");
    assert!(
        inside.contains(
            ": 3 (01/01/2024 XR CHEST PA; 02/01/2024 XR CHEST PA; 07/01/2024 XR CHEST PA)"
        ),
        "{inside}"
    );
    let none = note(&result, "no recorded DAP value").expect("a note");
    assert!(
        none.contains(
            ": 3 (04/01/2024 XR CHEST PA; 05/01/2024 XR CHEST PA; 06/01/2024 XR CHEST PA)"
        ),
        "{none}"
    );
}

#[test]
fn exams_with_no_dose_are_named_and_others_are_not() {
    let dir = tempfile::tempdir().unwrap();
    exam(
        dir.path(),
        1,
        &Image {
            dose: "0",
            ..Image::default()
        },
    );
    exam(
        dir.path(),
        2,
        &Image {
            dose: "",
            ..Image::default()
        },
    );
    exam(
        dir.path(),
        3,
        &Image {
            dose: "1",
            ..Image::default()
        },
    );
    // Zero on the image, a figure in the report: the exam has a dose.
    exam(
        dir.path(),
        4,
        &Image {
            dose: "0",
            ..Image::default()
        },
    );
    common::write_report(
        &dir.path().join("4/SR"),
        &Report {
            study_uid: "1.2.826.0.7.4",
            date: "20240104",
            doses: &[("0.00002", "")],
            ..Report::default()
        },
    );
    let result = scanned(dir.path());
    assert_eq!(result.report.no_dose_studies, 2);
    assert!(warned(&result, "no recorded DAP value: 2."));
    let none = note(&result, "no recorded DAP value").expect("a note");
    assert!(
        none.contains(": 2 (01/01/2024 XR CHEST PA; 02/01/2024 XR CHEST PA)"),
        "{none}"
    );
    assert_eq!(note(&result, "same shot"), None);
}

/// Two studies, days and all, holding one image each.
fn pair(first: &Image, second: &Image) -> ScanResult {
    let dir = tempfile::tempdir().unwrap();
    for (uid, image) in [("1.2.826.0.8.1", first), ("1.2.826.0.8.2", second)] {
        common::write_image(
            &dir.path().join(uid),
            &Image {
                study_uid: uid,
                ..*image
            },
        );
    }
    let result = scanned(dir.path());
    assert_eq!(result.records.len(), 2);
    result
}

#[test]
fn a_shot_in_two_exams_names_both_rows() {
    let taken = Image {
        dose: "2",
        time: "101500.250000",
        sop_instance: "1.1",
        device: ["ACME", "R1", "ROOM1", "77"],
        ..Image::default()
    };
    // A copy under another study: the same instant, value and device.
    let copy = Image {
        sop_instance: "1.2",
        ..taken
    };
    let result = pair(&taken, &copy);
    assert_eq!(result.report.shared_shots, 2);
    assert!(warned(&result, "same shot as another (saved twice?): 2."));
    let twice = note(&result, "same shot").expect("a note");
    assert!(
        twice.ends_with("Rows: 3+4 (15/01/2023 XR CHEST PA)."),
        "{twice}"
    );

    // The very same image, even with no time at all.
    let untimed = Image { time: "", ..taken };
    assert_eq!(pair(&untimed, &untimed).report.shared_shots, 2);

    // What tells two shots apart.
    for other in [
        Image {
            time: "101501",
            ..copy
        },
        Image { dose: "3", ..copy },
        Image {
            date: "20230116",
            ..copy
        },
        Image {
            device: ["ACME", "R1", "ROOM2", "78"],
            ..copy
        },
    ] {
        let result = pair(&taken, &other);
        assert_eq!(result.report.shared_shots, 0);
        assert_eq!(note(&result, "same shot"), None);
    }
    // A time of zeros, or none, stands for no time.
    for time in ["", "000000"] {
        let first = Image { time, ..taken };
        let second = Image { time, ..copy };
        assert_eq!(pair(&first, &second).report.shared_shots, 0, "{time:?}");
    }
}

#[test]
fn a_report_figure_in_two_exams_is_told_too() {
    let dir = tempfile::tempdir().unwrap();
    for (uid, started) in [
        ("1.9.1", "101500"),
        ("1.9.2", "101500"),
        ("1.9.3", "101700"),
    ] {
        common::write_report(
            &dir.path().join(uid),
            &Report {
                study_uid: uid,
                doses: &[("0.00002", started)],
                ..Report::default()
            },
        );
    }
    let result = scanned(dir.path());
    assert_eq!(result.records.len(), 3);
    assert_eq!(result.report.shared_shots, 2);
}

#[test]
fn files_left_out_are_counted_in_the_workbook() {
    let dir = tempfile::tempdir().unwrap();
    exam(
        dir.path(),
        1,
        &Image {
            dose: "1",
            ..Image::default()
        },
    );
    let clean = scanned(dir.path());
    for text in ["unreadable", "Truncated", "truncated", "not X-ray images"] {
        assert_eq!(note(&clean, text), None, "{text}");
    }

    // A CT file with a dose and one with a zero, a file cut short and one
    // that declares more than it holds.
    common::write_image(
        &dir.path().join("ct-zero"),
        &Image {
            study_uid: "1.2.826.0.7.8",
            date: "20240208",
            modality: "CT",
            dose: "0",
            ..Image::default()
        },
    );
    common::write_image(
        &dir.path().join("ct"),
        &Image {
            study_uid: "1.2.826.0.7.9",
            date: "20240209",
            modality: "CT",
            ..Image::default()
        },
    );
    // Another image of the first exam. Its last element is what gets cut, so
    // the exam it belongs to is still told.
    let source = dir.path().join("source");
    common::write_image(
        &source,
        &Image {
            study_uid: "1.2.826.0.7.1",
            date: "20240101",
            dose: "1",
            entrance: "0.25",
            ..Image::default()
        },
    );
    let whole = std::fs::read(&source).unwrap();
    std::fs::remove_file(&source).unwrap();
    std::fs::write(dir.path().join("cut"), &whole[..whole.len() - 3]).unwrap();
    let mut huge = whole[..132].to_vec();
    huge.extend_from_slice(&[0x02, 0x00, 0x10, 0x00, b'U', b'I', 0x12, 0x00]);
    huge.extend_from_slice(b"1.2.840.10008.1.2\0");
    huge.extend_from_slice(&[0x08, 0x00, 0x16, 0x00, 0xF0, 0xFF, 0xFF, 0x7F]);
    std::fs::write(dir.path().join("huge"), &huge).unwrap();

    let result = scanned(dir.path());
    assert_eq!(result.records.len(), 1);
    assert_eq!(result.report.other_with_dose, 1);
    assert_eq!(result.report.unreadable_files, 1);
    assert_eq!(result.report.truncated_files, 1);
    let other = note(&result, "not X-ray images").expect("a note");
    assert!(
        other.ends_with("not included: 1 (dates: 09/02/2024)."),
        "{other}"
    );
    let unreadable = note(&result, "unreadable files").expect("a note");
    assert!(unreadable.ends_with("left out: 1."), "{unreadable}");
    let truncated = note(&result, "truncated DICOM files").expect("a note");
    assert!(truncated.ends_with("used only in part: 1."), "{truncated}");
}
