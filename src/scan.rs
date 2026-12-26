//! Folder walk and study grouping: one record per `StudyInstanceUID`.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use dicom_dictionary_std::tags;

use crate::dicom_read::{DicomHeader, ReadError, read_header};
use crate::domain::{self, AgeGroup, DapUnit, XRAY_MODALITIES};
use crate::i18n::UiLang;

/// Exam description tags, highest priority first.
const DESCRIPTION_TAGS: [dicom_core::Tag; 7] = [
    tags::ACQUISITION_DEVICE_PROCESSING_DESCRIPTION,
    tags::SERIES_DESCRIPTION,
    tags::STUDY_DESCRIPTION,
    tags::REQUESTED_PROCEDURE_DESCRIPTION,
    tags::PERFORMED_PROCEDURE_STEP_DESCRIPTION,
    tags::PROTOCOL_NAME,
    tags::BODY_PART_EXAMINED,
];

/// How many unreadable files are listed by name.
const MAX_EXAMPLES: usize = 5;

/// One exam: one row of the archive sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudyRecord {
    /// Raw `StudyDate`, used for ordering and for the year and month.
    pub sort_date: String,
    pub date: String,
    /// Exam type as the original script computes it (Italian).
    pub exam_type: String,
    pub age: Option<AgeGroup>,
    /// Raw Image and Fluoroscopy Area Dose Product (0018,115E) of each image
    /// that has one, in the device's own unit, in the order the images were
    /// taken. An entrance dose is a different quantity and is never put here.
    pub daps: Vec<String>,
    /// No image has a dose-area product, only an entrance dose.
    pub entrance_only: bool,
}

impl StudyRecord {
    pub fn year(&self) -> String {
        self.sort_date.chars().take(4).collect()
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    pub files_scanned: u64,
    pub skipped_non_xray: u64,
    pub unreadable_files: u64,
    pub unreadable_examples: Vec<(PathBuf, String)>,
    pub unreadable_dirs: u64,
    /// Files that end early and were only partly read.
    pub truncated_files: u64,
    pub studies_found: usize,
    pub studies_without_date: usize,
    pub studies_without_type: usize,
    pub files_without_uid: u64,
    /// Studies with an entrance dose but no dose-area product.
    pub entrance_only_studies: usize,
    /// Studies whose dose looks wrong when read as dGy·cm².
    pub suspicious_as_dgycm2: usize,
    /// Studies whose dose looks wrong when read as Gy·m².
    pub suspicious_as_gym2: usize,
    pub elapsed: Duration,
}

impl ScanReport {
    pub fn suspicious_doses(&self, unit: DapUnit) -> usize {
        match unit {
            DapUnit::DGyCm2 => self.suspicious_as_dgycm2,
            DapUnit::GyM2 => self.suspicious_as_gym2,
        }
    }

    /// How many distinct data quality warnings apply.
    pub fn warning_count(&self, unit: DapUnit) -> usize {
        [
            self.unreadable_dirs > 0,
            self.unreadable_files > 0,
            self.truncated_files > 0,
            self.studies_without_date > 0,
            self.studies_without_type > 0,
            self.files_without_uid > 0,
            self.entrance_only_studies > 0,
            self.suspicious_doses(unit) > 0,
        ]
        .into_iter()
        .filter(|present| *present)
        .count()
    }

    /// Data quality warnings, in the requested interface language.
    pub fn warnings(&self, ui: UiLang, unit: DapUnit) -> Vec<String> {
        let mut out = Vec::new();
        if self.unreadable_dirs > 0 {
            out.push(ui.warn_unreadable_dirs(self.unreadable_dirs));
        }
        if self.unreadable_files > 0 {
            out.push(ui.warn_unreadable_files(self.unreadable_files));
            for (path, reason) in &self.unreadable_examples {
                out.push(domain::printable(&format!(
                    "    {}: {reason}",
                    path.display()
                )));
            }
        }
        if self.truncated_files > 0 {
            out.push(ui.warn_truncated_files(self.truncated_files));
        }
        if self.studies_without_date > 0 {
            out.push(ui.warn_no_date(self.studies_without_date));
        }
        if self.studies_without_type > 0 {
            out.push(ui.warn_no_type(self.studies_without_type));
        }
        if self.files_without_uid > 0 {
            out.push(ui.warn_no_uid(self.files_without_uid));
        }
        if self.entrance_only_studies > 0 {
            out.push(ui.warn_entrance_only(self.entrance_only_studies));
        }
        if self.suspicious_doses(unit) > 0 {
            out.push(ui.warn_suspicious_dose(self.suspicious_doses(unit), unit));
        }
        out
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    /// Dated studies, ordered by study date.
    pub records: Vec<StudyRecord>,
    pub report: ScanReport,
}

#[derive(Debug, Clone, Copy)]
pub struct ScanProgress {
    pub done: u64,
    pub total: u64,
    pub studies: usize,
    pub skipped: u64,
}

#[derive(Debug)]
pub struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("cancelled")
    }
}

impl std::error::Error for Cancelled {}

fn check(cancel: &AtomicBool) -> Result<(), Cancelled> {
    if cancel.load(Ordering::Relaxed) {
        Err(Cancelled)
    } else {
        Ok(())
    }
}

pub struct Walk {
    pub files: Vec<PathBuf>,
    pub unreadable_dirs: u64,
}

/// Files below `root` in `os.walk` order (a folder's files, then its
/// subfolders), with names sorted so results do not depend on the filesystem.
/// Symlinked folders are not followed and special files are ignored.
pub fn walk_files(root: &Path, cancel: &AtomicBool) -> Result<Walk, Cancelled> {
    let mut walk = Walk {
        files: Vec::new(),
        unreadable_dirs: 0,
    };
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        check(cancel)?;
        let Ok(entries) = fs::read_dir(&dir) else {
            walk.unreadable_dirs += 1;
            continue;
        };
        let mut files = Vec::new();
        let mut dirs = Vec::new();
        for entry in entries {
            let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|k| (e, k))) else {
                walk.unreadable_dirs += 1;
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file()
                || (kind.is_symlink() && fs::metadata(&path).is_ok_and(|m| m.is_file()))
            {
                files.push(path);
            }
        }
        files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        dirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        walk.files.append(&mut files);
        pending.extend(dirs.into_iter().rev());
    }
    Ok(walk)
}

#[derive(Default)]
struct Study {
    date_raw: String,
    age_raw: String,
    exam_type: String,
    doses: Vec<Dose>,
    has_entrance_dose: bool,
}

/// One image's dose-area product, with what tells its exposure from others.
struct Dose {
    /// When it was taken: date, time and instance number. Images that say
    /// nothing keep the order in which they were found.
    taken: (String, String, u64),
    /// Acquisition date and time; empty if the image has no acquisition time.
    acquired: String,
    raw: String,
    value: f64,
    /// Irradiation Event UID.
    event: String,
    /// SOP Instance UID.
    instance: String,
}

/// What two images of one exposure have in common. All include the value, so
/// images that disagree about the dose are always listed separately.
#[derive(PartialEq, Eq, Hash)]
enum Exposure {
    /// The device says they are one irradiation.
    Event(String, u64),
    /// Acquired at the same instant: a second rendering of one shot.
    Instant(String, u64),
    /// The same image stored twice.
    Image(String, u64),
    Unknown(usize),
}

impl Dose {
    fn exposure(&self, position: usize) -> Exposure {
        let value = self.value.to_bits();
        if !self.event.is_empty() {
            Exposure::Event(self.event.clone(), value)
        } else if !self.acquired.is_empty() {
            Exposure::Instant(self.acquired.clone(), value)
        } else if !self.instance.is_empty() {
            Exposure::Image(self.instance.clone(), value)
        } else {
            Exposure::Unknown(position)
        }
    }
}

/// The values of a study's exposures, first taken first, each exposure once.
fn exposure_values(mut doses: Vec<Dose>) -> Vec<String> {
    // Stable: images that tie keep the order in which they were found.
    doses.sort_by(|a, b| a.taken.cmp(&b.taken));
    let mut seen = HashSet::new();
    doses
        .into_iter()
        .enumerate()
        .filter(|(position, dose)| seen.insert(dose.exposure(*position)))
        .map(|(_, dose)| dose.raw)
        .collect()
}

/// Scan a folder tree and group X-ray files into studies.
pub fn scan(
    root: &Path,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanResult, Cancelled> {
    let started = Instant::now();
    let walk = walk_files(root, cancel)?;
    let total = walk.files.len() as u64;
    let mut report = ScanReport {
        unreadable_dirs: walk.unreadable_dirs,
        ..ScanReport::default()
    };

    let mut order: Vec<Study> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();

    for path in &walk.files {
        check(cancel)?;
        report.files_scanned += 1;
        match read_header(path) {
            Ok(header) => {
                report.truncated_files += u64::from(header.truncated);
                add_file(path, &header, &mut order, &mut by_key, &mut report);
            }
            Err(ReadError::NotDicom) => {}
            Err(ReadError::Unreadable(reason)) => {
                report.unreadable_files += 1;
                if report.unreadable_examples.len() < MAX_EXAMPLES {
                    report.unreadable_examples.push((path.clone(), reason));
                }
            }
        }
        on_progress(ScanProgress {
            done: report.files_scanned,
            total,
            studies: order.len(),
            skipped: report.skipped_non_xray,
        });
    }

    report.studies_found = order.len();
    let mut records = Vec::with_capacity(order.len());
    for study in order {
        if study.date_raw.is_empty() {
            report.studies_without_date += 1;
            continue;
        }
        if study.exam_type.is_empty() {
            report.studies_without_type += 1;
        }
        let entrance_only = study.doses.is_empty() && study.has_entrance_dose;
        report.entrance_only_studies += usize::from(entrance_only);
        let daps = exposure_values(study.doses);
        let suspicious =
            |unit| usize::from(daps.iter().any(|dap| domain::dose_is_suspicious(dap, unit)));
        report.suspicious_as_dgycm2 += suspicious(DapUnit::DGyCm2);
        report.suspicious_as_gym2 += suspicious(DapUnit::GyM2);
        records.push(StudyRecord {
            date: domain::format_date(&study.date_raw),
            age: domain::parse_age(&study.age_raw).map(AgeGroup::from_age),
            exam_type: study.exam_type,
            sort_date: study.date_raw,
            daps,
            entrance_only,
        });
    }
    // Stable: studies from the same day keep the order in which they were found.
    records.sort_by(|a, b| a.sort_date.cmp(&b.sort_date));

    report.elapsed = started.elapsed();
    Ok(ScanResult { records, report })
}

fn add_file(
    path: &Path,
    header: &DicomHeader,
    order: &mut Vec<Study>,
    by_key: &mut HashMap<String, usize>,
    report: &mut ScanReport,
) {
    let modality = header.value(tags::MODALITY).unwrap_or("").to_uppercase();
    if !modality.is_empty() && !XRAY_MODALITIES.contains(&modality.as_str()) {
        report.skipped_non_xray += 1;
        return;
    }

    let date_raw = header.value(tags::STUDY_DATE).unwrap_or("");
    let key = match header.value(tags::STUDY_INSTANCE_UID) {
        Some(uid) => uid.to_string(),
        None => {
            report.files_without_uid += 1;
            let manufacturer = header.value(tags::MANUFACTURER).unwrap_or("");
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            format!("{date_raw}|{manufacturer}|{name}")
        }
    };

    let index = *by_key.entry(key).or_insert_with(|| {
        order.push(Study {
            date_raw: date_raw.to_string(),
            age_raw: header.value(tags::PATIENT_AGE).unwrap_or("").to_string(),
            ..Study::default()
        });
        order.len() - 1
    });
    let study = &mut order[index];

    if study.exam_type.is_empty() {
        study.exam_type = domain::build_exam_type(
            header.value(tags::SOP_CLASS_UID).unwrap_or(""),
            DESCRIPTION_TAGS.iter().map(|t| header.value(*t)),
            path,
        );
    }

    // Text that is not a number has nothing to export.
    let raw = header.value(tags::IMAGE_AND_FLUOROSCOPY_AREA_DOSE_PRODUCT);
    if let Some((raw, value)) = raw.and_then(|raw| Some((raw, domain::parse_dose(raw)?))) {
        let text = |tags: &[dicom_core::Tag]| header.first(tags).unwrap_or("").to_string();
        let time = text(&[tags::ACQUISITION_TIME]);
        let acquired = if time.is_empty() {
            String::new()
        } else {
            format!("{} {time}", text(&[tags::ACQUISITION_DATE]))
        };
        let number = header.value(tags::INSTANCE_NUMBER);
        study.doses.push(Dose {
            taken: (
                text(&[tags::ACQUISITION_DATE, tags::CONTENT_DATE]),
                text(&[tags::ACQUISITION_TIME, tags::CONTENT_TIME]),
                number.and_then(|n| n.parse().ok()).unwrap_or(0),
            ),
            acquired,
            raw: raw.to_string(),
            value,
            event: text(&[tags::IRRADIATION_EVENT_UID]),
            instance: text(&[tags::SOP_INSTANCE_UID]),
        });
    }
    study.has_entrance_dose |= header
        .first(&[tags::ENTRANCE_DOSE_INM_GY, tags::ENTRANCE_DOSE])
        .is_some();
}
