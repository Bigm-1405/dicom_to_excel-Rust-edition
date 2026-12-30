//! Debug mode: print the relevant tags of the first readable DICOM files.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use dicom_core::Tag;
use dicom_dictionary_std::tags;

use crate::dicom_read::read_header;
use crate::domain::{self, DapChoice, DapUnit, printable};
use crate::i18n::UiLang;
use crate::scan::{Cancelled, walk_files};

const SHOWN_TAGS: [(Tag, &str); 19] = [
    (tags::SOP_CLASS_UID, "SOPClassUID"),
    (tags::MODALITY, "Modality"),
    (tags::STUDY_DATE, "StudyDate"),
    (tags::STUDY_DESCRIPTION, "StudyDescription"),
    (tags::SERIES_DESCRIPTION, "SeriesDescription"),
    (
        tags::REQUESTED_PROCEDURE_DESCRIPTION,
        "RequestedProcedureDescription",
    ),
    (
        tags::PERFORMED_PROCEDURE_STEP_DESCRIPTION,
        "PerformedProcedureStepDescription",
    ),
    (tags::PROTOCOL_NAME, "ProtocolName"),
    (
        tags::ACQUISITION_DEVICE_PROCESSING_DESCRIPTION,
        "AcquisitionDeviceProcessingDescription",
    ),
    (tags::BODY_PART_EXAMINED, "BodyPartExamined"),
    (tags::VIEW_POSITION, "ViewPosition"),
    (tags::PATIENT_AGE, "PatientAge"),
    (
        tags::IMAGE_AND_FLUOROSCOPY_AREA_DOSE_PRODUCT,
        "ImageAreaDoseProduct (raw dGy·cm²)",
    ),
    // What puts the dose columns in order.
    (tags::ACQUISITION_TIME, "AcquisitionTime"),
    (tags::INSTANCE_NUMBER, "InstanceNumber"),
    (tags::ENTRANCE_DOSE_INM_GY, "EntranceDoseInmGy"),
    (tags::ENTRANCE_DOSE, "EntranceDose"),
    (tags::STUDY_INSTANCE_UID, "StudyInstanceUID"),
    (tags::SERIES_INSTANCE_UID, "SeriesInstanceUID"),
];

/// One dumped file; values are in [`SHOWN_TAGS`] order.
#[derive(Debug, Clone)]
struct DumpedFile {
    name: String,
    folder: String,
    values: Vec<Option<String>>,
}

/// Raw tag values, kept structured so they can be shown in either language.
#[derive(Debug, Clone)]
pub struct DebugDump {
    root: String,
    max_files: u32,
    files: Vec<DumpedFile>,
}

impl DebugDump {
    /// In automatic mode no scan has decided yet, so both readings are shown.
    pub fn render(&self, ui: UiLang, choice: impl Into<DapChoice>) -> String {
        let choice = choice.into();
        let rule = "=".repeat(65);
        let mut out = String::new();
        let _ = writeln!(out, "{rule}");
        let _ = writeln!(out, "{}", ui.debug_header(self.max_files, &self.root));
        let _ = writeln!(out, "{rule}\n");

        for (index, file) in (1..).zip(&self.files) {
            let _ = writeln!(out, "{}", ui.debug_file(index, &file.name, &file.folder));
            for ((tag, label), value) in SHOWN_TAGS.iter().zip(&file.values) {
                match value {
                    Some(value) => {
                        // `{:?}` escapes control characters found in the file.
                        let _ = write!(out, "  {label:48} = {value:?}");
                        if *tag == tags::IMAGE_AND_FLUOROSCOPY_AREA_DOSE_PRODUCT {
                            let exported = match choice.fixed() {
                                Some(unit) => domain::format_dose(value, unit),
                                None => [DapUnit::DGyCm2, DapUnit::GyM2]
                                    .map(|unit| (unit, domain::format_dose(value, unit)))
                                    .into_iter()
                                    .filter(|(_, exported)| !exported.is_empty())
                                    .map(|(unit, exported)| {
                                        format!("{}: {exported}", unit.symbol())
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" | "),
                            };
                            if !exported.is_empty() {
                                let _ = write!(out, "  →  {exported}");
                            }
                        }
                        let _ = writeln!(out);
                    }
                    None => {
                        let _ = writeln!(out, "  {label:48} = {}", ui.cli_missing_value());
                    }
                }
            }
            out.push('\n');
        }
        out
    }
}

/// Collect the tags of up to `max_files` readable DICOM files below `root`.
pub fn debug_dump(
    root: &Path,
    max_files: u32,
    cancel: &AtomicBool,
) -> Result<DebugDump, Cancelled> {
    let mut dump = DebugDump {
        root: printable(&root.to_string_lossy()),
        max_files,
        files: Vec::new(),
    };
    for path in walk_files(root, cancel)?.files {
        if dump.files.len() as u64 >= u64::from(max_files) {
            break;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(Cancelled);
        }
        let Ok(header) = read_header(&path) else {
            continue;
        };
        dump.files.push(DumpedFile {
            name: printable(&path.file_name().unwrap_or_default().to_string_lossy()),
            folder: printable(
                &path
                    .parent()
                    .and_then(Path::file_name)
                    .unwrap_or_default()
                    .to_string_lossy(),
            ),
            values: SHOWN_TAGS
                .iter()
                .map(|(tag, _)| header.get(*tag).map(str::to_string))
                .collect(),
        });
    }
    Ok(dump)
}
