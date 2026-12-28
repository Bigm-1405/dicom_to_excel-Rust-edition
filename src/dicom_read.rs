//! Lenient DICOM header reader.
//!
//! The original script reads files with pydicom, which tolerates things that
//! strict readers reject (missing or wrong file-meta group length, unknown
//! transfer syntaxes, implicit VR data declared as explicit). Silently dropping
//! studies would corrupt the monthly counts, so the file meta group is parsed
//! here and the data set is handed to dicom-rs' token reader.
//!
//! Only a fixed list of tags is collected. Patient name and ID are never stored.
//! Files that lost their preamble, with or without the meta group, are read too:
//! the original script skipped them without a word, and whatever dose they hold.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use dicom_core::{Length, PrimitiveValue, Tag};
use dicom_dictionary_std::tags;
use dicom_parser::dataset::DataToken;
use dicom_parser::dataset::read::{DataSetReader, DataSetReaderOptions};
use dicom_transfer_syntax_registry::{TransferSyntax, entries};
use flate2::read::DeflateDecoder;

/// Every tag the program reads. All sit below pixel data.
pub const WANTED: [Tag; 29] = [
    tags::SOP_CLASS_UID,
    tags::SOP_INSTANCE_UID,
    tags::STUDY_DATE,
    tags::ACQUISITION_DATE,
    tags::ACQUISITION_DATE_TIME,
    tags::CONTENT_DATE,
    tags::ACQUISITION_TIME,
    tags::CONTENT_TIME,
    tags::IRRADIATION_EVENT_UID,
    tags::INSTANCE_NUMBER,
    tags::MODALITY,
    tags::MANUFACTURER,
    tags::MANUFACTURER_MODEL_NAME,
    tags::STATION_NAME,
    tags::DEVICE_SERIAL_NUMBER,
    tags::STUDY_DESCRIPTION,
    tags::SERIES_DESCRIPTION,
    tags::PATIENT_AGE,
    // For the age group of files that state no age; never shown.
    tags::PATIENT_BIRTH_DATE,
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

/// The dose-area product.
const DOSE: Tag = tags::IMAGE_AND_FLUOROSCOPY_AREA_DOSE_PRODUCT;

/// Sequences that describe other images, or values since replaced: a dose in
/// them is not this file's.
const NOT_ITS_OWN: [Tag; 3] = [
    tags::REFERENCED_IMAGE_SEQUENCE,
    tags::SOURCE_IMAGE_SEQUENCE,
    tags::ORIGINAL_ATTRIBUTES_SEQUENCE,
];

/// More values inside sequences than any image has.
const MAX_NESTED: usize = 16;

/// The characters of a text that are kept. DICOM allows names 64; a damaged
/// or hostile file can hold millions, which would be copied all over.
pub(crate) const MAX_TEXT: usize = 1_000;

/// A picture made of several shots names all their identifiers in one value.
const MAX_UID_LIST: usize = 10_000;

/// The text of a value stored with the type `UN`, which the parser hands over
/// as bytes: software that does not know a tag writes it so, and the text
/// stays. No more than `limit` characters of what is not UTF-8 are read.
pub(crate) fn unknown_text(bytes: &[u8], limit: usize) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        // Most likely Latin-1, which many devices in Europe write.
        Err(_) => Cow::Owned(bytes.iter().take(limit).map(|&b| char::from(b)).collect()),
    }
}

/// The first `limit` characters of `text`.
pub(crate) fn cut(text: &str, limit: usize) -> &str {
    text.char_indices()
        .nth(limit)
        .map_or(text, |(end, _)| &text[..end])
}

#[derive(Debug, Default)]
pub struct DicomHeader {
    values: BTreeMap<Tag, String>,
    /// Dose-area products stored inside sequences.
    pub nested_doses: Vec<String>,
    /// The file ends early; only the values before the cut are present.
    pub truncated: bool,
    /// The index of a disc (DICOMDIR), which holds no image.
    pub directory: bool,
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

/// What reads the elements of a data set.
pub(crate) trait Visitor {
    /// Take the next token; `false` ends the reading.
    fn token(&mut self, token: DataToken) -> bool;
    /// Whether anything is collected yet. A file that is cut short is then
    /// still of use.
    fn has_values(&self) -> bool;
}

/// Read the wanted header values of one file.
pub fn read_header(path: &Path) -> Result<DicomHeader, ReadError> {
    let mut collector = HeaderCollector::default();
    let ending = read_data_set(path, &mut collector)?;
    let header = collector.header;
    // A bare file has to say what it is; other binary files can look alike.
    if ending.bare
        && header.value(tags::SOP_CLASS_UID).is_none()
        && header.value(tags::SOP_INSTANCE_UID).is_none()
    {
        return Err(ReadError::NotDicom);
    }
    Ok(DicomHeader {
        truncated: ending.truncated,
        ..header
    })
}

/// Feed the data set of one DICOM file to `visitor`. Returns whether the file
/// ends early.
pub(crate) fn read_data_set(path: &Path, visitor: &mut dyn Visitor) -> Result<Ending, ReadError> {
    let mut file = File::open(path).map_err(unreadable)?;
    let file_len = file.metadata().map_err(unreadable)?.len();

    let mut preamble = [0u8; 132];
    match file.read_exact(&mut preamble) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Err(ReadError::NotDicom),
        Err(e) => return Err(unreadable(e)),
    }
    let bare = &preamble[128..] != MAGIC;
    // Some files have lost their first 132 bytes and nothing else.
    let meta_first = bare && starts_like_a_meta_group(&preamble);
    if bare {
        if !meta_first && !starts_like_a_data_set(&preamble) {
            return Err(ReadError::NotDicom);
        }
        file.rewind().map_err(unreadable)?;
    }

    // A malformed file must never take the whole scan down.
    let truncated = catch_unwind(AssertUnwindSafe(|| {
        let reader = BufReader::new(file);
        if bare && !meta_first {
            walk_little_endian(reader, true, file_len, visitor)
        } else {
            parse_after_magic(reader, file_len, visitor)
        }
    }))
    .unwrap_or_else(|_| Err(ReadError::Unreadable("parser panicked".to_string())));
    match truncated {
        Ok(truncated) => Ok(Ending { truncated, bare }),
        // Without the magic code nothing says the file was DICOM at all.
        Err(_) if bare => Err(ReadError::NotDicom),
        Err(error) => Err(error),
    }
}

/// How a data set was read.
pub(crate) struct Ending {
    /// The file ends early.
    pub truncated: bool,
    /// The file has no preamble or magic code.
    pub bare: bool,
}

/// A file meta group with nothing before it. Its elements are explicit VR.
fn starts_like_a_meta_group(head: &[u8; 132]) -> bool {
    let group = u16::from_le_bytes([head[0], head[1]]);
    let element = u16::from_le_bytes([head[2], head[3]]);
    group == 0x0002 && element <= 0x0002 && head[4..6].iter().all(u8::is_ascii_uppercase)
}

/// Whether a file without a preamble starts like a data set: an element of
/// group 0008, written with its VR or with a short length.
fn starts_like_a_data_set(head: &[u8; 132]) -> bool {
    let group = u16::from_le_bytes([head[0], head[1]]);
    let element = u16::from_le_bytes([head[2], head[3]]);
    let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    group == 0x0008
        && element < 0x0100
        && (head[4..6].iter().all(u8::is_ascii_uppercase) || length <= 1024)
}

fn parse_after_magic(
    mut reader: BufReader<File>,
    file_len: u64,
    visitor: &mut dyn Visitor,
) -> Result<bool, ReadError> {
    let syntax = read_meta_group(&mut reader).map_err(unreadable)?;
    match syntax.as_deref() {
        Some("1.2.840.10008.1.2.2") => walk(
            reader,
            &entries::EXPLICIT_VR_BIG_ENDIAN.erased(),
            file_len,
            visitor,
        ),
        Some("1.2.840.10008.1.2.1.99") => walk_little_endian(
            BufReader::new(DeflateDecoder::new(reader).take(MAX_INFLATED_STREAM)),
            false,
            MAX_INFLATED_VALUE,
            visitor,
        ),
        // Compressed and private syntaxes encode the data set as explicit VR.
        declared => walk_little_endian(
            reader,
            declared == Some("1.2.840.10008.1.2"),
            file_len,
            visitor,
        ),
    }
}

/// Tell implicit from explicit VR the way pydicom does: by whether the two
/// bytes after the first tag look like a VR code, whatever was declared. (The
/// dictionary-based guess of dicom-rs misreads explicit files whose first
/// element is written as `UN`.)
fn walk_little_endian<R: Read>(
    mut source: R,
    declared_implicit: bool,
    max_value: u64,
    visitor: &mut dyn Visitor,
) -> Result<bool, ReadError> {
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
    walk(
        io::Cursor::new(head).chain(source),
        &syntax,
        max_value,
        visitor,
    )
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

/// Give each token of the data set to `visitor`. Returns whether the data ends
/// early.
fn walk<R: Read>(
    source: R,
    syntax: &TransferSyntax,
    max_value: u64,
    visitor: &mut dyn Visitor,
) -> Result<bool, ReadError> {
    let reader =
        DataSetReader::new_with_ts_options(source, syntax, DataSetReaderOptions::default())
            .map_err(unreadable)?;

    // Lists and items that have begun and not ended.
    let mut open = 0u64;
    for token in reader {
        let token = match token {
            Ok(token) => token,
            // As pydicom does, keep what a truncated file still holds. The
            // half-read value is dropped, unlike pydicom: it would be wrong.
            Err(error) if is_truncation(&error) && visitor.has_values() => return Ok(true),
            Err(error) => return Err(unreadable(error)),
        };
        let declared = match &token {
            DataToken::ElementHeader(element) => Some((element.tag, element.len)),
            _ => None,
        };
        match token {
            DataToken::SequenceStart { .. }
            | DataToken::PixelSequenceStart
            | DataToken::ItemStart { .. } => open += 1,
            DataToken::SequenceEnd | DataToken::ItemEnd => open = open.saturating_sub(1),
            _ => {}
        }
        if !visitor.token(token) {
            // It has all it wants: what follows does not matter.
            return Ok(false);
        }
        // Checked before the value is read, and so before it is allocated.
        if let Some((tag, length)) = declared
            && exceeds(length, max_value)
        {
            return Err(ReadError::Unreadable(format!(
                "element {tag} declares more bytes than the file holds"
            )));
        }
    }
    // The parser takes an end just before an element, or within its tag, for
    // the end of the data set, even inside a list.
    Ok(open > 0)
}

/// Pulls the root-level wanted values out of a data set, and any dose-area
/// product stored further down.
#[derive(Default)]
struct HeaderCollector {
    header: DicomHeader,
    /// For each open sequence, whether a dose inside it is this file's.
    sequences: Vec<bool>,
    pending: Option<Tag>,
}

impl Visitor for HeaderCollector {
    fn token(&mut self, token: DataToken) -> bool {
        match token {
            DataToken::ElementHeader(element) => {
                let wanted = match self.sequences.last() {
                    None if element.tag > LAST_WANTED => return false,
                    None => WANTED.contains(&element.tag),
                    Some(own) => *own && element.tag == DOSE,
                };
                self.pending = wanted.then_some(element.tag);
            }
            DataToken::PrimitiveValue(value) => {
                if let Some(tag) = self.pending.take() {
                    let limit = if tag == tags::IRRADIATION_EVENT_UID {
                        MAX_UID_LIST
                    } else {
                        MAX_TEXT
                    };
                    let text = match &value {
                        // The one wanted value that is a number, not a text.
                        PrimitiveValue::U8(bytes)
                            if tag == tags::ENTRANCE_DOSE && bytes.len() == 2 =>
                        {
                            Cow::Owned(u16::from_le_bytes([bytes[0], bytes[1]]).to_string())
                        }
                        PrimitiveValue::U8(bytes) => unknown_text(bytes, limit),
                        _ => value.to_str(),
                    };
                    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
                    let text = cut(text, limit);
                    if self.sequences.is_empty() {
                        self.header.values.insert(tag, text.to_string());
                    } else if self.header.nested_doses.len() < MAX_NESTED {
                        self.header.nested_doses.push(text.to_string());
                    }
                }
            }
            DataToken::SequenceStart { tag, .. } => {
                // Only a DICOMDIR has this one, and nothing else in it counts.
                if self.sequences.is_empty() && tag == tags::DIRECTORY_RECORD_SEQUENCE {
                    self.header.directory = true;
                    return false;
                }
                if self.sequences.is_empty() && tag > LAST_WANTED {
                    return false;
                }
                let own = self.sequences.last().copied().unwrap_or(true);
                self.sequences.push(own && !NOT_ITS_OWN.contains(&tag));
                self.pending = None;
            }
            DataToken::PixelSequenceStart => return false,
            DataToken::SequenceEnd => {
                self.sequences.pop();
            }
            _ => {}
        }
        true
    }

    fn has_values(&self) -> bool {
        !self.header.values.is_empty()
    }
}
