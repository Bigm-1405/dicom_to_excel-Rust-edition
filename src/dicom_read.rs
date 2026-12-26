//! Lenient DICOM header reader.
//!
//! The original script reads files with pydicom, which tolerates things that
//! strict readers reject (missing or wrong file-meta group length, unknown
//! transfer syntaxes, implicit VR data declared as explicit). Silently dropping
//! studies would corrupt the monthly counts, so the file meta group is parsed
//! here and the data set is handed to dicom-rs' token reader.
//!
//! Only a fixed list of tags is collected. Patient name and ID are never stored.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use dicom_core::{Length, Tag};
use dicom_dictionary_std::tags;
use dicom_parser::dataset::DataToken;
use dicom_parser::dataset::read::{DataSetReader, DataSetReaderOptions};
use dicom_transfer_syntax_registry::{TransferSyntax, entries};
use flate2::read::DeflateDecoder;

/// Every tag the program reads. All sit below pixel data.
pub const WANTED: [Tag; 24] = [
    tags::SOP_CLASS_UID,
    tags::SOP_INSTANCE_UID,
    tags::STUDY_DATE,
    tags::ACQUISITION_DATE,
    tags::CONTENT_DATE,
    tags::ACQUISITION_TIME,
    tags::CONTENT_TIME,
    tags::IRRADIATION_EVENT_UID,
    tags::INSTANCE_NUMBER,
    tags::MODALITY,
    tags::MANUFACTURER,
    tags::STUDY_DESCRIPTION,
    tags::SERIES_DESCRIPTION,
    tags::PATIENT_AGE,
    tags::BODY_PART_EXAMINED,
    tags::PROTOCOL_NAME,
    tags::IMAGE_AND_FLUOROSCOPY_AREA_DOSE_PRODUCT,
    tags::ACQUISITION_DEVICE_PROCESSING_DESCRIPTION,
    tags::STUDY_INSTANCE_UID,
    tags::SERIES_INSTANCE_UID,
    tags::REQUESTED_PROCEDURE_DESCRIPTION,
    tags::PERFORMED_PROCEDURE_STEP_DESCRIPTION,
    tags::ENTRANCE_DOSE,
    tags::ENTRANCE_DOSE_INM_GY,
];

/// Reading stops after this tag; nothing later is needed.
const LAST_WANTED: Tag = tags::ENTRANCE_DOSE_INM_GY;

/// Upper bound on one value inside a deflated stream, whose size is unknown.
const MAX_INFLATED_VALUE: u64 = 256 * 1024 * 1024;

/// Upper bound on how much of a deflated stream is inflated at all, so a small
/// crafted file cannot keep the scan busy for hours.
const MAX_INFLATED_STREAM: u64 = 1024 * 1024 * 1024;

/// Magic code preceding the file meta group.
const MAGIC: &[u8] = b"DICM";

#[derive(Debug, Default)]
pub struct DicomHeader {
    values: BTreeMap<Tag, String>,
    /// The file ends early; only the values before the cut are present.
    pub truncated: bool,
}

impl DicomHeader {
    /// The value of a tag, padding removed. `None` when the tag is absent.
    pub fn get(&self, tag: Tag) -> Option<&str> {
        self.values.get(&tag).map(String::as_str)
    }

    /// The original script's `_tag`: the first of `candidates` holding a
    /// non-empty value other than "NONE".
    pub fn value(&self, tag: Tag) -> Option<&str> {
        self.get(tag)
            .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("NONE"))
    }

    pub fn first(&self, candidates: &[Tag]) -> Option<&str> {
        candidates.iter().find_map(|t| self.value(*t))
    }
}

#[derive(Debug)]
pub enum ReadError {
    /// No `DICM` magic at offset 128. pydicom rejects these files too.
    NotDicom,
    /// A DICOM file (or a file that could not be opened) that cannot be read.
    Unreadable(String),
}

fn unreadable(error: impl std::fmt::Display) -> ReadError {
    ReadError::Unreadable(error.to_string())
}

/// Read the wanted header values of one file.
pub fn read_header(path: &Path) -> Result<DicomHeader, ReadError> {
    let mut file = File::open(path).map_err(unreadable)?;
    let file_len = file.metadata().map_err(unreadable)?.len();

    let mut preamble = [0u8; 132];
    match file.read_exact(&mut preamble) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Err(ReadError::NotDicom),
        Err(e) => return Err(unreadable(e)),
    }
    if &preamble[128..] != MAGIC {
        return Err(ReadError::NotDicom);
    }

    // A malformed file must never take the whole scan down.
    catch_unwind(AssertUnwindSafe(|| {
        parse_after_magic(BufReader::new(file), file_len)
    }))
    .unwrap_or_else(|_| Err(ReadError::Unreadable("parser panicked".to_string())))
}

fn parse_after_magic(mut reader: BufReader<File>, file_len: u64) -> Result<DicomHeader, ReadError> {
    let syntax = read_meta_group(&mut reader).map_err(unreadable)?;
    match syntax.as_deref() {
        Some("1.2.840.10008.1.2.2") => {
            collect(reader, &entries::EXPLICIT_VR_BIG_ENDIAN.erased(), file_len)
        }
        Some("1.2.840.10008.1.2.1.99") => collect_little_endian(
            BufReader::new(DeflateDecoder::new(reader).take(MAX_INFLATED_STREAM)),
            false,
            MAX_INFLATED_VALUE,
        ),
        // Compressed and private syntaxes encode the data set as explicit VR.
        declared => collect_little_endian(reader, declared == Some("1.2.840.10008.1.2"), file_len),
    }
}

/// Tell implicit from explicit VR the way pydicom does: by whether the two
/// bytes after the first tag look like a VR code, whatever was declared. (The
/// dictionary-based guess of dicom-rs misreads explicit files whose first
/// element is written as `UN`.)
fn collect_little_endian<R: Read>(
    mut source: R,
    declared_implicit: bool,
    max_value: u64,
) -> Result<DicomHeader, ReadError> {
    let mut head = Vec::with_capacity(6);
    source
        .by_ref()
        .take(6)
        .read_to_end(&mut head)
        .map_err(unreadable)?;
    let implicit = match head.get(4..6) {
        Some(vr) => !vr.iter().all(u8::is_ascii_uppercase),
        None => declared_implicit,
    };
    let syntax = if implicit {
        entries::IMPLICIT_VR_LITTLE_ENDIAN.erased()
    } else {
        entries::EXPLICIT_VR_LITTLE_ENDIAN.erased()
    };
    collect(io::Cursor::new(head).chain(source), &syntax, max_value)
}

/// Walk group 0002 (always explicit VR little endian) and return the
/// transfer syntax UID. Leaves the reader at the first data set element.
fn read_meta_group(reader: &mut BufReader<File>) -> io::Result<Option<String>> {
    let mut transfer_syntax = None;
    loop {
        let start = reader.stream_position()?;
        let mut tag = [0u8; 4];
        match reader.read_exact(&mut tag) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e),
        }
        if u16::from_le_bytes([tag[0], tag[1]]) != 0x0002 {
            reader.seek(SeekFrom::Start(start))?;
            break;
        }
        let element = u16::from_le_bytes([tag[2], tag[3]]);

        let mut vr = [0u8; 2];
        reader.read_exact(&mut vr)?;
        let long_form = matches!(
            &vr,
            b"OB"
                | b"OD"
                | b"OF"
                | b"OL"
                | b"OV"
                | b"OW"
                | b"SQ"
                | b"SV"
                | b"UC"
                | b"UN"
                | b"UR"
                | b"UT"
                | b"UV"
        );
        let length = if long_form {
            let mut bytes = [0u8; 6];
            reader.read_exact(&mut bytes)?;
            u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]])
        } else {
            let mut bytes = [0u8; 2];
            reader.read_exact(&mut bytes)?;
            u32::from(u16::from_le_bytes(bytes))
        };
        if length > 0x1_0000 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "implausible file meta element length",
            ));
        }

        let mut value = vec![0u8; length as usize];
        reader.read_exact(&mut value)?;
        if element == 0x0010 {
            let uid = String::from_utf8_lossy(&value);
            transfer_syntax = Some(uid.trim_matches([' ', '\0']).to_string());
        }
    }
    Ok(transfer_syntax)
}

fn exceeds(length: Length, limit: u64) -> bool {
    length.get().is_some_and(|len| u64::from(len) > limit)
}

/// Whether the error was caused by the data ending too soon.
fn is_truncation(error: &(dyn std::error::Error + 'static)) -> bool {
    std::iter::successors(Some(error), |e| e.source())
        .filter_map(|e| e.downcast_ref::<io::Error>())
        .any(|e| e.kind() == io::ErrorKind::UnexpectedEof)
}

/// Pull root-level wanted values out of the data set token stream.
fn collect<R: Read>(
    source: R,
    syntax: &TransferSyntax,
    max_value: u64,
) -> Result<DicomHeader, ReadError> {
    let reader =
        DataSetReader::new_with_ts_options(source, syntax, DataSetReaderOptions::default())
            .map_err(unreadable)?;

    let mut header = DicomHeader::default();
    let mut depth = 0u32;
    let mut pending: Option<Tag> = None;

    for token in reader {
        let token = match token {
            Ok(token) => token,
            // As pydicom does, keep what a truncated file still holds. The
            // half-read value is dropped, unlike pydicom: it would be wrong.
            Err(error) if is_truncation(&error) && !header.values.is_empty() => {
                header.truncated = true;
                break;
            }
            Err(error) => return Err(unreadable(error)),
        };
        match token {
            DataToken::ElementHeader(element) => {
                if depth == 0 && element.tag > LAST_WANTED {
                    break;
                }
                // Checked before the value is read, and so before it is allocated.
                if exceeds(element.len, max_value) {
                    return Err(ReadError::Unreadable(format!(
                        "element {} declares more bytes than the file holds",
                        element.tag
                    )));
                }
                pending = (depth == 0 && WANTED.contains(&element.tag)).then_some(element.tag);
            }
            DataToken::PrimitiveValue(value) => {
                if let Some(tag) = pending.take() {
                    let text = value.to_str();
                    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
                    header.values.insert(tag, text.to_string());
                }
            }
            DataToken::SequenceStart { tag, .. } => {
                if depth == 0 && tag > LAST_WANTED {
                    break;
                }
                depth += 1;
                pending = None;
            }
            DataToken::PixelSequenceStart => break,
            DataToken::SequenceEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Ok(header)
}
