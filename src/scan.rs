//! Folder walk and study grouping: one record per `StudyInstanceUID`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use dicom_dictionary_std::tags;

use crate::dicom_read::{DicomHeader, ReadError, read_header};
use crate::domain::{
    self, AgeGroup, DapChoice, DapUnit, OTHER_IMAGING_MODALITIES, XRAY_MODALITIES,
};
use crate::dose_report::{self, DoseReport, ReportDose, read_dose_report};
use crate::i18n::UiLang;
use crate::matching::{self, Pictured, Source};
use crate::names::{self, Label, Name, Stated};
use crate::rows::{self, Member, Picture, Rows, Sorted};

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
/// The most modalities counted by name, and the longest name kept.
const MAX_MODALITIES: usize = 20;
const MAX_MODALITY_NAME: usize = 16;

/// One exam: one row of the archive sheet. A study with several exams, such as
/// two projections, makes a row for each.
#[derive(Debug, Clone, PartialEq)]
pub struct StudyRecord {
    /// Raw `StudyDate`, used for ordering and for the year and month.
    pub sort_date: String,
    pub date: String,
    /// What the exam is called, in Italian; see [`crate::names`].
    pub exam_type: String,
    pub age: Option<AgeGroup>,
    /// The exam's dose-area products with the images' values (0018,115E) read
    /// as dGy·cm²: every image's, first taken first, and those that only the
    /// device's dose report has. An entrance dose is a different quantity and
    /// is never put here.
    pub daps_dgycm2: Vec<Dap>,
    /// The same with the images' values read as Gy·m².
    pub daps_gym2: Vec<Dap>,
    /// The same as automatic mode reads them: each image in the unit of its
    /// device, which need not be one unit for the whole study.
    pub daps_auto: Vec<Dap>,
    /// No value is listed, only an entrance dose is known.
    pub entrance_only: bool,
    /// No image was saved: only a dose report knows of this exam.
    pub report_only: bool,
    /// Its dose report holds a value that could not be read.
    pub unread_report: bool,
    /// The units in which the images of one of its devices agree with more of
    /// the study's own dose report than in the other unit.
    pub proven_units: Vec<DapUnit>,
    /// The unit automatic mode reads the images' values in; of devices that
    /// write different ones, that of the first.
    pub auto_unit: DapUnit,
    /// Why that unit; `None` if no value would differ in the other.
    pub auto_basis: Option<UnitBasis>,
    /// Some value is read as Gy·m² on the size of the numbers alone.
    pub size_guessed: bool,
    /// Its dose report states doses and none of them is that of a saved image,
    /// read as automatic mode reads them.
    pub report_disagrees: bool,
    /// No value above zero, neither on an image nor in a report.
    pub no_dose: bool,
    /// A value was found inside a sequence.
    pub nested_dose: bool,
    /// An image holds text where its value should be that is not a number.
    pub unreadable_dose: bool,
    /// What tells each of its shots from all others; see `same_shots`.
    pub shots: Vec<String>,
    /// The irradiation identifiers of its pictures and of its report's lines.
    /// The two may be filed under different studies; see `same_shots`.
    pub pictured_events: BTreeSet<String>,
    pub reported_events: BTreeSet<String>,
    /// How many images were taken: the shots a picture was saved of and those
    /// only the dose report lists; see `images_taken`.
    pub images_taken: usize,
    /// Its files give different dates or age groups, so one of them is wrong.
    pub contradictory: bool,
    /// Its pictures are described as different things, such as a chest and a
    /// knee, so one type cannot describe them all.
    pub mixed_names: bool,
    /// It lists equal doses that may be two exposures or one saved twice.
    pub indistinct_doses: bool,
    /// Image and dose report give different values for one exposure, or an
    /// exposure may be listed twice.
    pub report_conflict: bool,
    /// The unit automatic mode reads its images in is not certain.
    pub unit_uncertain: bool,
    /// Its images are from a device whose values are, wherever they can be
    /// compared with its dose reports, this power of ten times theirs when
    /// read as dGy·cm².
    pub device_factor: Option<i32>,
}

/// What automatic mode goes by, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitBasis {
    /// The study's own dose report agrees with its images.
    Report,
    /// The reports of other studies from the same device do.
    Device,
    /// No report says anything, and every value of the device would be
    /// impossibly small in dGy·cm².
    Size,
    /// Nothing says: the DICOM standard, dGy·cm².
    Standard,
}

/// How automatic mode read a set of studies, counting those with a value that
/// the unit changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutoUnits {
    pub dgycm2: usize,
    pub gym2: usize,
    /// The same studies by [`UnitBasis`].
    pub by_report: usize,
    pub by_device: usize,
    pub by_size: usize,
    pub by_standard: usize,
}

impl AutoUnits {
    pub fn of<'a>(records: impl IntoIterator<Item = &'a StudyRecord>) -> Self {
        let mut units = Self::default();
        for record in records {
            let Some(basis) = record.auto_basis else {
                continue;
            };
            match record.auto_unit {
                DapUnit::DGyCm2 => units.dgycm2 += 1,
                DapUnit::GyM2 => units.gym2 += 1,
            }
            *match basis {
                UnitBasis::Report => &mut units.by_report,
                UnitBasis::Device => &mut units.by_device,
                UnitBasis::Size => &mut units.by_size,
                UnitBasis::Standard => &mut units.by_standard,
            } += 1;
        }
        units
    }
}

/// One dose-area product of a study, as the workbook lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Dap {
    /// In Gy·m², with the unit.
    pub cell: String,
    /// The number itself, in full; `None` where the text holds none that a
    /// spreadsheet can add up.
    pub value: Option<f64>,
    /// It can hardly be right, so it is highlighted for checking.
    pub suspicious: bool,
    /// It is an image's value read in a unit that is not certain, so it is
    /// highlighted too.
    pub doubtful: bool,
    /// Only the device's dose report has it, no saved image.
    pub from_report: bool,
}

impl StudyRecord {
    /// The year the study date starts with, or `????` if it starts with none.
    pub fn year(&self) -> String {
        let year: String = self.sort_date.chars().take(4).collect();
        match year.parse() {
            Ok(value) if year.len() == 4 && domain::YEARS.contains(&value) => year,
            _ => "????".to_string(),
        }
    }

    /// Whether the dose report speaks against reading the images in `unit`.
    pub fn unit_doubted(&self, unit: DapUnit) -> bool {
        self.proven_units.contains(&unit.other())
    }

    /// The unit this study's images are read in.
    pub fn unit_for(&self, choice: DapChoice) -> DapUnit {
        choice.fixed().unwrap_or(self.auto_unit)
    }

    /// The values to list under the user's choice of unit.
    pub fn daps_for(&self, choice: DapChoice) -> &[Dap] {
        match choice.fixed() {
            Some(unit) => self.daps(unit),
            None => &self.daps_auto,
        }
    }

    /// The values to list when the images' are read in `unit`.
    pub fn daps(&self, unit: DapUnit) -> &[Dap] {
        match unit {
            DapUnit::DGyCm2 => &self.daps_dgycm2,
            DapUnit::GyM2 => &self.daps_gym2,
        }
    }
}

/// The values that only dose reports have.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FromReports {
    pub values: usize,
    /// Studies with at least one of them.
    pub studies: usize,
}

impl FromReports {
    pub(crate) fn add(&mut self, daps: &[Dap]) {
        let values = daps.iter().filter(|dap| dap.from_report).count();
        self.values += values;
        self.studies += usize::from(values > 0);
    }
}

/// What a scan saw. `studies_found` and `studies_without_date` count studies; the other counts of studies here count
/// rows of the sheet, of which a study has one for each exam that it names.
#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    pub files_scanned: u64,
    pub skipped_non_xray: u64,
    /// The same files by modality. A disc's index is `DICOMDIR`, and the empty
    /// name stands for all beyond [`MAX_MODALITIES`].
    pub skipped_modalities: BTreeMap<String, u64>,
    pub unreadable_files: u64,
    pub unreadable_examples: Vec<(PathBuf, String)>,
    pub unreadable_dirs: u64,
    /// Links that are not followed and lead out of the folder, or to nothing.
    pub unfollowed_links: u64,
    /// The first few of them.
    pub link_examples: Vec<PathBuf>,
    /// Files in the trash folders of a disk, which are not read.
    pub trashed_files: u64,
    /// Files that end early and were only partly read.
    pub truncated_files: u64,
    pub studies_found: usize,
    pub studies_without_date: usize,
    pub studies_without_type: usize,
    pub files_without_uid: u64,
    /// Studies whose files give different dates or age groups.
    pub contradictory_studies: usize,
    /// Dose reports of studies that have CT, MR, ultrasound or nuclear medicine
    /// images and no radiograph. They make no row.
    pub other_procedure_reports: u64,
    /// Studies with an entrance dose but no dose-area product.
    pub entrance_only_studies: usize,
    /// Studies whose dose looks wrong when read as dGy·cm².
    pub suspicious_as_dgycm2: usize,
    /// Studies whose dose looks wrong when read as Gy·m².
    pub suspicious_as_gym2: usize,
    /// Dose reports that state a dose-area product.
    pub dose_reports: u64,
    /// What they add when the images' values are read as dGy·cm².
    pub from_reports_dgycm2: FromReports,
    /// And when they are read as Gy·m².
    pub from_reports_gym2: FromReports,
    /// Studies with no saved image, listed from their dose report.
    pub report_only_studies: usize,
    /// Dose reports holding a value that could not be read.
    pub unread_reports: u64,
    /// Those of them that name no exam, so that nothing of theirs is listed.
    pub unplaced_reports: u64,
    pub unread_examples: Vec<PathBuf>,
    /// Studies whose dose report speaks against dGy·cm².
    pub unit_doubt_dgycm2: usize,
    /// Studies whose dose report speaks against Gy·m².
    pub unit_doubt_gym2: usize,
    /// How automatic mode reads the studies.
    pub auto_units: AutoUnits,
    /// Studies that hold a shot another study holds too.
    pub shared_shots: usize,
    /// Studies with no dose-area product above zero anywhere.
    pub no_dose_studies: usize,
    /// Studies with a value found inside a sequence.
    pub nested_dose_studies: usize,
    /// Studies with an image whose value is not a number.
    pub unreadable_dose_studies: usize,
    /// Files that are not X-ray images, left out although they carry a dose.
    pub other_with_dose: u64,
    /// Their study dates, as written in the files.
    pub other_with_dose_dates: BTreeSet<String>,
    /// Studies whose dose looks wrong as automatic mode reads them.
    pub suspicious_auto: usize,
    /// What dose reports add in automatic mode.
    pub from_reports_auto: FromReports,
    /// Studies whose dose report matches none of their images.
    pub report_disagrees: usize,
    /// Studies that automatic mode reads in a unit that is not certain.
    pub unit_uncertain_studies: usize,
    /// Studies with a value read as Gy·m² on the size of the numbers alone.
    pub size_guessed_studies: usize,
    /// Studies with a `device_factor`.
    pub device_factor_studies: usize,
    pub elapsed: Duration,
}

impl ScanReport {
    /// Count a file that is not of an X-ray exam under its modality. The name
    /// comes from the file, so only its letters and digits are kept.
    fn skip(&mut self, modality: &str) {
        self.skipped_non_xray += 1;
        let mut name: String = modality
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(MAX_MODALITY_NAME)
            .collect();
        if name.is_empty() {
            name.push('?');
        }
        let full = self.skipped_modalities.len() >= MAX_MODALITIES;
        if full && !self.skipped_modalities.contains_key(&name) {
            name.clear();
        }
        *self.skipped_modalities.entry(name).or_default() += 1;
    }

    fn note_unreadable(&mut self, path: &Path, reason: String) {
        self.unreadable_files += 1;
        if self.unreadable_examples.len() < MAX_EXAMPLES {
            self.unreadable_examples.push((path.to_path_buf(), reason));
        }
    }

    /// Count a dose report of which not everything could be read.
    fn note_unread(&mut self, path: Option<&Path>) {
        self.unread_reports += 1;
        if self.unread_examples.len() < MAX_EXAMPLES {
            self.unread_examples.extend(path.map(Path::to_path_buf));
        }
    }

    pub fn suspicious_doses(&self, choice: impl Into<DapChoice>) -> usize {
        match choice.into() {
            DapChoice::Auto => self.suspicious_auto,
            DapChoice::DGyCm2 => self.suspicious_as_dgycm2,
            DapChoice::GyM2 => self.suspicious_as_gym2,
        }
    }

    pub fn from_reports(&self, choice: impl Into<DapChoice>) -> FromReports {
        match choice.into() {
            DapChoice::Auto => self.from_reports_auto,
            DapChoice::DGyCm2 => self.from_reports_dgycm2,
            DapChoice::GyM2 => self.from_reports_gym2,
        }
    }

    /// Studies whose dose report says the images are not in the unit forced on
    /// them. Automatic mode follows the report, so it has none.
    pub fn unit_doubt(&self, choice: impl Into<DapChoice>) -> usize {
        match choice.into() {
            DapChoice::Auto => 0,
            DapChoice::DGyCm2 => self.unit_doubt_dgycm2,
            DapChoice::GyM2 => self.unit_doubt_gym2,
        }
    }

    /// Studies read as Gy·m² on the size of their numbers alone.
    fn guessed(&self, choice: DapChoice) -> usize {
        match choice {
            DapChoice::Auto => self.size_guessed_studies,
            _ => 0,
        }
    }

    fn uncertain(&self, choice: DapChoice) -> usize {
        match choice {
            DapChoice::Auto => self.unit_uncertain_studies,
            _ => 0,
        }
    }

    /// Studies of a device that differs from its reports by a factor. Forced
    /// to Gy·m², the values are not read in a unit this would speak of.
    fn factored(&self, choice: DapChoice) -> usize {
        match choice {
            DapChoice::GyM2 => 0,
            _ => self.device_factor_studies,
        }
    }

    /// What to say when `unit_doubt` is not zero. Studies that speak against
    /// the other unit are the ones that confirm this one.
    pub fn unit_doubt_warning(&self, ui: UiLang, unit: DapUnit) -> String {
        let confirmed = self.unit_doubt(unit.other());
        ui.warn_unit_doubt(self.unit_doubt(unit), confirmed, unit)
    }

    /// How many distinct data quality warnings apply.
    pub fn warning_count(&self, choice: impl Into<DapChoice>) -> usize {
        let choice = choice.into();
        [
            self.unreadable_dirs > 0,
            self.unfollowed_links > 0,
            self.trashed_files > 0,
            self.unreadable_files > 0,
            self.truncated_files > 0,
            self.studies_without_date > 0,
            self.studies_without_type > 0,
            self.files_without_uid > 0,
            self.contradictory_studies > 0,
            self.other_procedure_reports > 0,
            self.entrance_only_studies > 0,
            self.suspicious_doses(choice) > 0,
            self.unit_doubt(choice) > 0,
            self.guessed(choice) > 0,
            self.uncertain(choice) > 0,
            self.factored(choice) > 0,
            self.report_disagrees > 0,
            self.unread_reports > 0,
            self.shared_shots > 0,
            self.no_dose_studies > 0,
            self.nested_dose_studies > 0,
            self.unreadable_dose_studies > 0,
            self.other_with_dose > 0,
        ]
        .into_iter()
        .filter(|present| *present)
        .count()
    }

    /// Data quality warnings, in the requested interface language.
    pub fn warnings(&self, ui: UiLang, choice: impl Into<DapChoice>) -> Vec<String> {
        let choice = choice.into();
        let mut out = Vec::new();
        // These change what the workbook holds, so they come first.
        if let Some(unit) = choice.fixed()
            && self.unit_doubt(unit) > 0
        {
            out.push(self.unit_doubt_warning(ui, unit));
        }
        if self.guessed(choice) > 0 {
            out.push(ui.warn_size_guess(self.guessed(choice)));
        }
        if self.uncertain(choice) > 0 {
            out.push(ui.warn_unit_uncertain(self.uncertain(choice)));
        }
        if self.factored(choice) > 0 {
            out.push(ui.warn_device_factor(self.factored(choice)));
        }
        if self.report_disagrees > 0 {
            out.push(ui.warn_report_disagrees(self.report_disagrees));
        }
        if self.shared_shots > 0 {
            out.push(ui.warn_shared_shots(self.shared_shots));
        }
        if self.no_dose_studies > 0 {
            out.push(ui.warn_no_dose(self.no_dose_studies));
        }
        if self.unreadable_dose_studies > 0 {
            out.push(ui.warn_unreadable_dose(self.unreadable_dose_studies));
        }
        if self.nested_dose_studies > 0 {
            out.push(ui.warn_nested_dose(self.nested_dose_studies));
        }
        if self.other_with_dose > 0 {
            out.push(ui.warn_other_with_dose(self.other_with_dose));
        }
        if self.other_procedure_reports > 0 {
            out.push(ui.warn_other_procedure_reports(self.other_procedure_reports));
        }
        if self.contradictory_studies > 0 {
            out.push(ui.warn_contradictory(self.contradictory_studies));
        }
        if self.unread_reports > 0 {
            out.push(ui.warn_unread_reports(self.unread_reports));
            for path in &self.unread_examples {
                out.push(domain::printable(&format!("    {}", path.display())));
            }
        }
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
        if self.unfollowed_links > 0 {
            out.push(ui.warn_links(self.unfollowed_links));
            for path in &self.link_examples {
                out.push(domain::printable(&format!("    {}", path.display())));
            }
        }
        if self.trashed_files > 0 {
            out.push(ui.warn_trash(self.trashed_files));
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
        if self.suspicious_doses(choice) > 0 {
            out.push(ui.warn_suspicious_dose(self.suspicious_doses(choice), choice));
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
    /// Links to folders that are not followed and lead out of the chosen
    /// folder, and links that lead to nothing.
    pub unfollowed_links: u64,
    /// The first few of them.
    pub link_examples: Vec<PathBuf>,
    /// Files in the trash folders of a disk, which are not read.
    pub trashed_files: u64,
}

/// A folder into which a disk or a desktop moves what is deleted.
fn is_trash(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    matches!(name.as_str(), ".trashes" | ".trash" | "$recycle.bin") || name.starts_with(".trash-")
}

/// How many files a folder holds, hidden ones aside. None is opened.
fn count_files(folder: PathBuf, cancel: &AtomicBool) -> Result<u64, Cancelled> {
    let mut count = 0;
    let mut pending = vec![folder];
    while let Some(dir) = pending.pop() {
        check(cancel)?;
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(entry.path()),
                Ok(kind) if kind.is_file() => {
                    let hidden = entry.file_name().to_string_lossy().starts_with('.');
                    count += u64::from(!hidden);
                }
                _ => {}
            }
        }
    }
    Ok(count)
}

/// Why a file that is not DICOM should have been an image, if its name or its
/// lack of content says so. A copy that did not finish leaves such files.
fn lost_image(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_string_lossy();
    // macOS writes "._IM1" beside each file on many USB sticks.
    if name.starts_with('.') {
        return None;
    }
    let named_so = path.extension().is_some_and(|extension| {
        ["dcm", "dicom", "ima"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    });
    // Empty, or only zeros where the preamble and magic code would be.
    let mut head = Vec::with_capacity(132);
    File::open(path)
        .ok()?
        .take(132)
        .read_to_end(&mut head)
        .ok()?;
    let blank = head.iter().all(|&byte| byte == 0);
    if blank && (named_so || name.bytes().any(|byte| byte.is_ascii_digit())) {
        Some(if head.is_empty() {
            "empty file"
        } else {
            "holds only zeros"
        })
    } else {
        named_so.then_some("no DICOM data, although its name says so")
    }
}

/// Files below `root` in `os.walk` order (a folder's files, then its
/// subfolders), with names sorted so results do not depend on the filesystem.
/// Symlinked folders are not followed, the trash folders below `root` are not
/// read, and special files are ignored.
pub fn walk_files(root: &Path, cancel: &AtomicBool) -> Result<Walk, Cancelled> {
    let mut walk = Walk {
        files: Vec::new(),
        unreadable_dirs: 0,
        unfollowed_links: 0,
        link_examples: Vec::new(),
        trashed_files: 0,
    };
    let real_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        check(cancel)?;
        let Ok(entries) = fs::read_dir(&dir) else {
            walk.unreadable_dirs += 1;
            continue;
        };
        let mut files = Vec::new();
        let mut dirs = Vec::new();
        let mut links = Vec::new();
        for entry in entries {
            let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|k| (e, k))) else {
                walk.unreadable_dirs += 1;
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if is_trash(&entry.file_name()) {
                    walk.trashed_files += count_files(path, cancel)?;
                } else {
                    dirs.push(path);
                }
            } else if kind.is_file()
                || (kind.is_symlink() && fs::metadata(&path).is_ok_and(|m| m.is_file()))
            {
                files.push(path);
            } else if kind.is_symlink()
                // A link to a folder is not followed: a loop would never end,
                // and files would be read twice. What it leads to inside the
                // chosen folder is read where it is.
                && !fs::canonicalize(&path).is_ok_and(|target| target.starts_with(&real_root))
            {
                links.push(path);
            }
        }
        walk.unfollowed_links += links.len() as u64;
        links.sort();
        links.truncate(MAX_EXAMPLES - walk.link_examples.len());
        walk.link_examples.append(&mut links);
        files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        dirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        walk.files.append(&mut files);
        pending.extend(dirs.into_iter().rev());
    }
    Ok(walk)
}

/// Where a file's word about its exam comes from, the most telling first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Radiograph,
    /// A screenshot or another file that is not a radiograph.
    Picture,
    Report,
}

/// When a file was made: date, time, instance number and SOP Instance UID.
type Taken = (String, String, u64, String);

/// What one file says of its exam.
struct Said {
    origin: Origin,
    /// `StudyDate` as written.
    date: String,
    age: Option<AgeGroup>,
    /// The date of birth, empty if none. For the age group alone: it must
    /// never be written, printed or logged.
    birth: String,
    taken: Taken,
}

#[derive(Default)]
struct Study {
    /// What made its files one exam.
    key: Option<Key>,
    /// What each of its files says. The exam's date, age and name are decided
    /// only when all files are read, so that the order of reading and the names
    /// of the files change nothing.
    said: Vec<Said>,
    /// What its files call it, each name with the first file that gives it.
    names: BTreeMap<Name, (Origin, Taken)>,
    /// What the descriptions of the whole study state.
    general: Stated,
    doses: Vec<Dose>,
    /// Pictures that state no value of their own.
    undosed: Vec<Undosed>,
    has_entrance_dose: bool,
    /// A radiograph, or another picture, holds a value that is not a number.
    unreadable_dose: bool,
    unreadable_copy_dose: bool,
    /// What the dose reports state, each exposure once.
    reported: Vec<ReportDose>,
    report_only: bool,
    unread_report: bool,
    /// The first of its dose reports, to name if their values are left out.
    report_file: Option<PathBuf>,
}

impl Study {
    fn take_name(&mut self, name: Name, origin: Origin, taken: Taken) {
        if !name.is_empty() {
            let origin = (origin, taken);
            let first = self.names.entry(name).or_insert_with(|| origin.clone());
            *first = origin.min(first.clone());
        }
    }

    /// What the exam is called, and whether its pictures are described as
    /// different things. Radiographs decide; without one that has a name, the
    /// other pictures; then the dose reports.
    fn name(&self) -> (Name, bool) {
        let best = self.names.values().map(|(origin, _)| *origin).min();
        let mut said: Vec<(&(Origin, Taken), &Name)> = self
            .names
            .iter()
            .filter(|(_, (origin, _))| Some(*origin) == best)
            .map(|(name, first)| (first, name))
            .collect();
        said.sort();
        names::of_exam(
            &said
                .into_iter()
                .map(|(_, name)| name.clone())
                .collect::<Vec<_>>(),
        )
    }
}

/// What tells one X-ray device from another: manufacturer, model, station and
/// serial number, as far as the images say. Never shown or exported.
type Device = [String; 4];

/// DICOM allows no longer names; a crafted file's must not be copied onto every
/// dose at any length.
const MAX_DEVICE_TEXT: usize = 64;

/// No study comes from this many devices: a crafted one must not have its report
/// matched once for each.
const MAX_DEVICES: usize = 16;

const DEVICE_TAGS: [dicom_core::Tag; 4] = [
    tags::MANUFACTURER,
    tags::MANUFACTURER_MODEL_NAME,
    tags::STATION_NAME,
    tags::DEVICE_SERIAL_NUMBER,
];

/// One image's dose-area product, with what tells its exposure from others.
struct Dose {
    /// When it was taken: date, time and instance number.
    taken: (String, String, u64),
    /// Acquisition date and time, to the second or finer; empty otherwise.
    acquired: String,
    raw: String,
    value: f64,
    /// One unit of the last digit that `raw` writes.
    step: f64,
    /// Found inside a sequence, not where the standard puts it.
    nested: bool,
    /// Irradiation Event UID.
    event: String,
    /// SOP Instance UID.
    instance: String,
    /// A screenshot, a picture made from several shots, or another file that is
    /// not a radiograph.
    copy: bool,
    /// The device that wrote it.
    device: Device,
    /// What its tags call it.
    label: Label,
    /// It, or a copy of it, holds an entrance dose, or a value that is not a number.
    entrance: bool,
    unreadable: bool,
}

/// A saved picture with no dose value of its own: it was taken all the same.
struct Undosed {
    /// Irradiation Event UID.
    event: String,
    /// Acquisition date and time, to the second or finer; empty otherwise.
    acquired: String,
    /// SOP Instance UID.
    instance: String,
    /// Not a radiograph, as for [`Dose`].
    copy: bool,
    /// When it was taken: date, time and instance number.
    taken: (String, String, u64),
    /// As for [`Dose`].
    label: Label,
    entrance: bool,
    unreadable: bool,
}

/// The exposures already listed, by what tells one from another. Two images are
/// one exposure if they are the same file with the same value; or name the same
/// irradiation with values equal but for rounding; or were acquired in the same
/// second with the same value, unless both name an irradiation. Each entry says
/// which exposure it belongs to.
#[derive(Default)]
struct Listed<'a> {
    files: HashMap<(&'a str, u64), usize>,
    /// The values and their last digits of each irradiation.
    events: HashMap<&'a str, Vec<(f64, f64, usize)>>,
    /// By moment and value: whether an image there names no irradiation.
    moments: HashMap<(&'a str, u64), (bool, usize)>,
}

/// No irradiation has this many values: a crafted file must not make every
/// image be compared with every other.
const MAX_VALUES_OF_ONE_EVENT: usize = 64;

impl<'a> Listed<'a> {
    /// Takes in the image at `place`. Returns the place of its exposure: its own,
    /// or that of the image it repeats.
    fn take(&mut self, dose: &'a Dose, place: usize) -> usize {
        let value = dose.value.to_bits();
        let named = !dose.event.is_empty();
        let file = (dose.instance.as_str(), value);
        let moment = (dose.acquired.as_str(), value);
        let known = self
            .files
            .get(&file)
            .copied()
            .or_else(|| {
                let same = self.events.get(dose.event.as_str())?;
                same.iter()
                    .find(|&&(other, step, _)| matching::close(dose.value, dose.step, other, step))
                    .map(|&(.., of)| of)
            })
            .or_else(|| {
                let &(unnamed, of) = self.moments.get(&moment)?;
                (unnamed || !named).then_some(of)
            });
        let of = known.unwrap_or(place);
        // A copy of this file is the same exposure, also if it is not listed itself.
        if !dose.instance.is_empty() {
            self.files.entry(file).or_insert(of);
        }
        // So is one of its second: but a copy that is not listed may only add the
        // moment, never open it to other irradiations.
        if !dose.acquired.is_empty() {
            let entry = self.moments.entry(moment).or_insert((false, of));
            entry.0 |= known.is_none() && !named;
        }
        if known.is_none() && named {
            let values = self.events.entry(&dose.event).or_default();
            if values.len() < MAX_VALUES_OF_ONE_EVENT {
                values.push((dose.value, dose.step, of));
            }
        }
        of
    }
}

/// The images of a study's exposures, first taken first, each exposure once.
fn exposures(mut doses: Vec<Dose>) -> Vec<Dose> {
    // Images of the same moment go by their identifier, never by file name.
    fn order(a: &Dose, b: &Dose) -> std::cmp::Ordering {
        (&a.taken, &a.instance, &a.raw, &a.event).cmp(&(&b.taken, &b.instance, &b.raw, &b.event))
    }
    // Those that say most are looked at first: with an irradiation id, then with
    // a time, so that a poorer copy finds them.
    doses.sort_by(|a, b| {
        let poor = |dose: &Dose| (dose.event.is_empty(), dose.acquired.is_empty());
        poor(a).cmp(&poor(b)).then_with(|| order(a, b))
    });
    let of: Vec<usize> = {
        let mut listed = Listed::default();
        let places = doses.iter().enumerate();
        places
            .map(|(place, dose)| listed.take(dose, place))
            .collect()
    };
    // Of an exposure's copies, the value is that of the best one: in the standard
    // place, and most precise.
    let mut best: Vec<usize> = (0..doses.len()).collect();
    for (place, &of) in of.iter().enumerate() {
        let rank = |dose: &Dose| (dose.nested, dose.step);
        if rank(&doses[place]) < rank(&doses[best[of]]) {
            best[of] = place;
        }
    }
    let copies: Vec<(usize, Label, bool, bool)> = of
        .iter()
        .enumerate()
        .filter(|&(place, &of)| place != of)
        .map(|(place, &of)| {
            let dose = &doses[place];
            (of, dose.label.clone(), dose.entrance, dose.unreadable)
        })
        .collect();
    for (of, label, entrance, unreadable) in copies {
        doses[of].label.add(&label);
        doses[of].entrance |= entrance;
        doses[of].unreadable |= unreadable;
    }
    for (place, &from) in best.iter().enumerate() {
        if from != place {
            let Dose {
                value,
                step,
                nested,
                ..
            } = doses[from];
            let raw = doses[from].raw.clone();
            let dose = &mut doses[place];
            (dose.raw, dose.value, dose.step, dose.nested) = (raw, value, step, nested);
        }
    }
    let mut kept: Vec<Dose> = doses
        .into_iter()
        .zip(of)
        .enumerate()
        .filter_map(|(place, (dose, of))| (of == place).then_some(dose))
        .collect();
    kept.sort_by(order);
    kept
}

/// Whether equal doses remain of which nothing says whether they are two
/// exposures or one picture saved twice: no irradiation id, no time to the
/// second and no line in the report. `stated` tells which images have one.
fn indistinct(images: &[Dose], stated: &[bool]) -> bool {
    // By value: how many images with an identifier, and whether one says nothing.
    let mut equal: HashMap<u64, (usize, bool)> = HashMap::new();
    for (dose, stated) in images.iter().zip(stated) {
        if !dose.instance.is_empty() {
            let same = equal.entry(dose.value.to_bits()).or_default();
            same.0 += 1;
            same.1 |= dose.event.is_empty() && dose.acquired.is_empty() && !stated;
        }
    }
    equal.values().any(|&(images, silent)| images > 1 && silent)
}

/// Whether a time of day says at least the second, and is not the zeros that
/// stand for "unknown".
fn to_the_second(time: &str) -> bool {
    time.len() >= 6 && time.bytes().any(|b| matches!(b, b'1'..=b'9'))
}

/// Whether files of this SOP class are not radiographs: screenshots (secondary
/// capture), presentation states, reports, raw data, waveforms, documents and
/// folder indexes.
fn not_a_radiograph(class: &str) -> bool {
    const ROOT: &str = "1.2.840.10008.5.1.4.1.1.";
    let kind = class.strip_prefix(ROOT).unwrap_or("");
    let kind = kind.split('.').next().unwrap_or("");
    matches!(kind, "7" | "9" | "11" | "66" | "88" | "104") || class == "1.2.840.10008.1.3.10"
}

/// A picture made from several shots names them all, as `1.9.1\1.9.2`. If each
/// of them has a picture of its own, it is a copy: no exposure and no image.
fn mark_composites(doses: &mut [Dose], others: &mut [Undosed]) {
    let single: HashSet<String> = doses
        .iter()
        .map(|dose| &dose.event)
        .chain(others.iter().map(|picture| &picture.event))
        .filter(|event| !event.is_empty() && !event.contains('\\'))
        .cloned()
        .collect();
    let composite =
        |event: &str| event.contains('\\') && event.split('\\').all(|one| single.contains(one));
    for dose in doses {
        dose.copy |= composite(&dose.event);
    }
    for picture in others {
        picture.copy |= composite(&picture.event);
    }
}

/// Whether a study has a radiograph. Beside one, a file that is not one says
/// nothing of the shots that were taken.
fn has_radiographs(doses: &[Dose], others: &[Undosed]) -> bool {
    doses.iter().any(|dose| !dose.copy) || others.iter().any(|picture| !picture.copy)
}

/// What has been seen of the pictures of a study.
#[derive(Default)]
struct Seen<'a> {
    events: HashSet<&'a str>,
    instants: HashSet<&'a str>,
    /// Instants of pictures that carry no irradiation id.
    anonymous: HashSet<&'a str>,
    instances: HashSet<&'a str>,
}

impl<'a> Seen<'a> {
    /// Whether a picture is another of a shot, or a copy of a file, seen
    /// before. The device's irradiation id decides where both have one.
    fn knows(&self, event: &str, acquired: &str, instance: &str) -> bool {
        self.instances.contains(instance)
            || if event.is_empty() {
                self.instants.contains(acquired)
            } else {
                self.events.contains(event) || self.anonymous.contains(acquired)
            }
    }

    fn add(&mut self, event: &'a str, acquired: &'a str, instance: &'a str) {
        for (set, value) in [
            (&mut self.events, event),
            (&mut self.instants, acquired),
            (&mut self.instances, instance),
        ] {
            if !value.is_empty() {
                set.insert(value);
            }
        }
        if event.is_empty() && !acquired.is_empty() {
            self.anonymous.insert(acquired);
        }
    }
}

/// A radiograph without a value that is of the same shot as a listed one may say what that one does not: its
/// projection, for one. `counted` are the places of the shots known only from such pictures.
fn share_labels(images: &mut [Dose], others: &mut [Undosed], counted: &[usize]) {
    // By identifier: the one listed shot that bears it, the images first, then the counted pictures.
    fn one_of<'a>(ids: impl Iterator<Item = &'a str>) -> HashMap<&'a str, Option<usize>> {
        let mut found = HashMap::new();
        for (shot, id) in ids.enumerate().filter(|(_, id)| !id.is_empty()) {
            found
                .entry(id)
                .and_modify(|one| *one = None)
                .or_insert(Some(shot));
        }
        found
    }
    let shared: Vec<(usize, Label, bool, bool)> = {
        let listed = |image: fn(&Dose) -> &str, picture: fn(&Undosed) -> &str| {
            let pictures = counted.iter().map(|&place| picture(&others[place]));
            one_of(images.iter().map(image).chain(pictures))
        };
        let files = listed(|dose| &dose.instance, |picture| &picture.instance);
        let events = listed(|dose| &dose.event, |picture| &picture.event);
        let moments = listed(|dose| &dose.acquired, |picture| &picture.acquired);
        let found = |map: &HashMap<&str, Option<usize>>, id: &str| map.get(id).copied().flatten();
        let named = |shot: usize| match shot.checked_sub(images.len()) {
            None => !images[shot].event.is_empty(),
            Some(picture) => !others[counted[picture]].event.is_empty(),
        };
        let listed_already: HashSet<usize> = counted.iter().copied().collect();
        (others.iter().enumerate())
            .filter(|(place, picture)| !picture.copy && !listed_already.contains(place))
            .filter_map(|(_, picture)| {
                // As `Seen` tells that two files are of one shot.
                let of = found(&files, &picture.instance)
                    .or_else(|| found(&events, &picture.event))
                    .or_else(|| {
                        found(&moments, &picture.acquired)
                            .filter(|&of| picture.event.is_empty() || !named(of))
                    })?;
                Some((
                    of,
                    picture.label.clone(),
                    picture.entrance,
                    picture.unreadable,
                ))
            })
            .collect()
    };
    for (of, label, entrance, unreadable) in shared {
        let (to_label, to_entrance, to_unreadable) = match of.checked_sub(images.len()) {
            None => {
                let dose = &mut images[of];
                (&mut dose.label, &mut dose.entrance, &mut dose.unreadable)
            }
            Some(picture) => {
                let picture = &mut others[counted[picture]];
                (
                    &mut picture.label,
                    &mut picture.entrance,
                    &mut picture.unreadable,
                )
            }
        };
        to_label.fill(&label);
        *to_entrance |= entrance;
        *to_unreadable |= unreadable;
    }
}

/// The shots that are known only from pictures without a dose value, each by one
/// of them: those that are not of the same irradiation, moment or file as one
/// another or as a picture that has a value. A screenshot counts only if there
/// is nothing else.
fn silent_shots(doses: &[Dose], others: &[Undosed]) -> Vec<usize> {
    let radiographs = has_radiographs(doses, others);
    let mut seen = Seen::default();
    for dose in doses.iter().filter(|dose| !(dose.copy && radiographs)) {
        seen.add(&dose.event, &dose.acquired, &dose.instance);
    }
    let mut pictures: Vec<(usize, &Undosed)> = others
        .iter()
        .enumerate()
        .filter(|(_, picture)| !(picture.copy && radiographs))
        .collect();
    // Those with an irradiation id first, so that a twin without one finds them
    // in whatever order the files were read; the rest by their identifiers.
    pictures.sort_by_key(|(_, picture)| {
        let id = (&picture.acquired, &picture.instance);
        (picture.event.is_empty(), &picture.event, id)
    });
    let mut shots = Vec::new();
    for (place, picture) in pictures {
        let Undosed {
            event,
            acquired,
            instance,
            ..
        } = picture;
        if !seen.knows(event, acquired, instance) {
            shots.push(place);
        }
        seen.add(event, acquired, instance);
    }
    shots
}

/// How many images were taken: every shot a picture was saved of, with a value
/// (`with_value`) or without one, and every shot that only the dose report
/// lists. A picture without a value may be the very one of such a line, so the
/// two are not added up. Nor are pictures and lines that are `unrelated`: not
/// one agrees, from a device whose reports have never agreed with a picture, so
/// they may be the same shots written differently.
fn images_taken(with_value: usize, without: usize, report_only: usize, unrelated: bool) -> usize {
    if unrelated {
        (with_value + without).max(report_only)
    } else {
        with_value + without.max(report_only)
    }
}

/// The images as matching needs them, each value read in the unit given with it.
fn for_matching<'a>(images: impl IntoIterator<Item = (&'a Dose, DapUnit)>) -> Vec<Pictured<'a>> {
    images
        .into_iter()
        .map(|(dose, unit)| Pictured {
            value: unit.in_gym2(dose.value),
            step: unit.in_gym2(dose.step),
            taken: (&dose.taken.0, &dose.taken.1),
            event: &dose.event,
        })
        .collect()
}

/// A study's values as the workbook lists them, each image's read in its unit of
/// `units` and highlighted where `doubtful` says so.
fn list(
    images: &[Dose],
    reported: &[ReportDose],
    units: &[DapUnit],
    doubtful: &[bool],
) -> Vec<(Member, Dap)> {
    // A report names its unit, so nothing about it is doubtful.
    let of_report = |r: usize, from_report| Dap {
        cell: domain::format_gym2(reported[r].value),
        value: Some(reported[r].value).filter(|value| value.is_finite()),
        suspicious: domain::report_dose_is_suspicious(reported[r].value),
        doubtful: false,
        from_report,
    };
    let pictures = for_matching(images.iter().zip(units.iter().copied()));
    matching::listing(&pictures, reported, true)
        .into_iter()
        .map(|source| match source {
            Source::Image(i) => {
                let dap = Dap {
                    cell: domain::format_dose(&images[i].raw, units[i]),
                    value: domain::parse_dose(&images[i].raw)
                        .map(|value| units[i].in_gym2(value))
                        .filter(|value| value.is_finite()),
                    suspicious: domain::dose_is_suspicious(&images[i].raw, units[i]),
                    doubtful: doubtful[i],
                    from_report: false,
                };
                (Member::Image(i), dap)
            }
            // The report's value of a shot that has an image.
            Source::Instead(r) => (Member::Line(r), of_report(r, false)),
            Source::Report(r) => (Member::Line(r), of_report(r, true)),
        })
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
        unfollowed_links: walk.unfollowed_links,
        link_examples: walk.link_examples,
        trashed_files: walk.trashed_files,
        ..ScanReport::default()
    };

    let mut found = Found::default();
    for path in &walk.files {
        check(cancel)?;
        report.files_scanned += 1;
        let read = read_header(path).and_then(|header| {
            let dose_report = if dose_report::is_structured_report(&header) {
                Some(read_dose_report(path)?)
            } else {
                None
            };
            Ok((header, dose_report))
        });
        match read {
            Ok((header, dose_report)) => {
                let cut =
                    header.truncated || dose_report.as_ref().is_some_and(|f| f.is_cut(&header));
                report.truncated_files += u64::from(cut);
                match dose_report {
                    Some(dose_report) if dose_report.has_dose() => {
                        if header_uid(&header).is_some() {
                            report.dose_reports += 1;
                            add_report(path, &header, dose_report, &mut found);
                        } else {
                            // It cannot be listed with the exam it is of.
                            report.unplaced_reports += 1;
                            report.note_unread(Some(path));
                        }
                    }
                    _ => add_file(path, &header, &mut found, &mut report),
                }
            }
            Err(ReadError::NotDicom) => {
                if let Some(reason) = lost_image(path) {
                    report.note_unreadable(path, reason.to_string());
                }
            }
            Err(ReadError::Unreadable(reason)) => report.note_unreadable(path, reason),
        }
        on_progress(ScanProgress {
            done: report.files_scanned,
            total,
            studies: found.studies.len(),
            skipped: report.skipped_non_xray,
        });
    }

    attach_reports(&mut found, &mut report, cancel)?;
    report.studies_found = found.studies.len();
    let mut judged = Vec::with_capacity(found.studies.len());
    for mut study in found.studies {
        check(cancel)?;
        let (date, other_dates) = exam_date(&study.said);
        if date.is_empty() {
            report.studies_without_date += 1;
            continue;
        }
        let (age, other_ages) = exam_age(&study.said);
        let age = age.or_else(|| age_from_birth(&study.said, &date));
        let (name, mixed_names) = study.name();
        mark_composites(&mut study.doses, &mut study.undosed);
        let radiographs = has_radiographs(&study.doses, &study.undosed);
        // A screenshot's or composite's dose is that of the exam or of several
        // shots. It counts only if no radiograph of the exam has a dose, and
        // the dose report does not list the shots either.
        let measured = study
            .doses
            .iter()
            .any(|dose| !dose.copy && dose.value > 0.0);
        // A report too big to be matched is dropped below: it lists nothing.
        let lists_shots = study.reported.iter().any(|line| line.value > 0.0)
            && study.doses.len().saturating_mul(study.reported.len()) <= dose_report::MAX_PAIRS;
        let mut set_aside = Vec::new();
        if measured {
            study.doses.retain(|dose| !dose.copy);
        } else if lists_shots {
            (set_aside, study.doses) = std::mem::take(&mut study.doses)
                .into_iter()
                .partition(|dose| dose.copy);
        }
        let says_more = set_aside
            .iter()
            .any(|copy| states_more(copy, &study.reported));
        let silent = silent_shots(&study.doses, &study.undosed);
        let images = exposures(std::mem::take(&mut study.doses));
        // Matching a made-up exam with very many values would take minutes: its
        // pictures are listed, and its report counts as one that was not read.
        if images.len().saturating_mul(study.reported.len()) > dose_report::MAX_PAIRS {
            study.reported = Vec::new();
            study.unread_report = true;
            report.note_unread(study.report_file.as_deref());
        }
        let proven = judge_devices(&images, &study.reported);
        // What was left aside still shows which unit its device writes.
        let shown = judge_devices(&set_aside, &study.reported);
        judged.push(Judged {
            study,
            images,
            radiographs,
            silent,
            proven,
            set_aside: set_aside.into_iter().zip(shown).collect(),
            says_more,
            date,
            age,
            contradictory: other_dates || other_ages,
            name,
            mixed_names,
        });
    }
    // By date; the exams of one day in the order in which they began, then by
    // what made them one exam. No file name decides anything.
    judged.sort_by(|a, b| {
        let order = |exam: &Judged| (exam.date.clone(), began(&exam.study.said));
        order(a)
            .cmp(&order(b))
            .then_with(|| a.study.key.cmp(&b.study.key))
    });
    let units = decide_units(&judged);
    let mut records = Vec::with_capacity(judged.len());
    for (judged, decided) in judged.into_iter().zip(units) {
        check(cancel)?;
        add_rows(judged, decided, &mut report, &mut records);
    }
    report.shared_shots = same_shots(&records.iter().collect::<Vec<_>>())
        .iter()
        .map(Vec::len)
        .sum();
    report.auto_units = AutoUnits::of(&records);

    report.elapsed = started.elapsed();
    check(cancel)?;
    Ok(ScanResult { records, report })
}

/// What tells each of a study's shots from every other shot: the same one in
/// two studies means it was saved, or reported, twice. A shot is known by what
/// the device calls it, or by when it was taken together with its value.
fn shots<'a>(images: impl Iterator<Item = &'a Dose>, reported: &[&ReportDose]) -> Vec<String> {
    let exact = |date: &str, time: &str| !date.is_empty() && to_the_second(time);
    let mut shots = Vec::new();
    for dose in images {
        let value = dose.value.to_bits();
        if !dose.event.is_empty() {
            shots.push(format!("E|{}|{value}", dose.event));
        }
        if !dose.instance.is_empty() {
            shots.push(format!("I|{}|{value}", dose.instance));
        }
        let (date, time) = (&dose.taken.0, &dose.taken.1);
        if exact(date, time) {
            let device = dose.device.join("|");
            shots.push(format!("T|{device}|{date}|{time}|{value}"));
        }
    }
    for dose in reported {
        if let Some((date, time)) = &dose.started
            && exact(date, time)
        {
            shots.push(format!("R|{date}|{time}|{}", dose.value.to_bits()));
        }
    }
    shots
}

/// An identifier found in more rows than this does not tell one shot: a device
/// that writes the same one everywhere must not tie the whole archive together.
const MAX_ROWS_OF_ONE_SHOT: usize = 8;

/// The groups of records, by position, that hold a shot of one another.
pub fn same_shots(records: &[&StudyRecord]) -> Vec<Vec<usize>> {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    fn tie(parent: &mut [usize], i: usize, j: usize) {
        let (a, b) = (root(parent, i), root(parent, j));
        // The earliest row stands for its group.
        parent[a.max(b)] = a.min(b);
    }
    let mut parent: Vec<usize> = (0..records.len()).collect();
    let mut first: HashMap<&str, usize> = HashMap::new();
    // By irradiation identifier: whether a report lists it, and the rows.
    let mut events: HashMap<&str, (bool, Vec<usize>)> = HashMap::new();
    for (i, record) in records.iter().enumerate() {
        for shot in &record.shots {
            let other = *first.entry(shot).or_insert(i);
            tie(&mut parent, i, other);
        }
        let pictured = record.pictured_events.iter().map(|event| (event, false));
        let reported = record.reported_events.iter().map(|event| (event, true));
        for (event, listed) in pictured.chain(reported) {
            let (by_report, rows) = events.entry(event).or_default();
            *by_report |= listed;
            if rows.last() != Some(&i) {
                rows.push(i);
            }
        }
    }
    // A report and the picture of its shot may be filed under two studies. The
    // identifier alone ties them: their values may be written in two units.
    for (_, rows) in events
        .values()
        .filter(|(by_report, rows)| *by_report && rows.len() <= MAX_ROWS_OF_ONE_SHOT)
    {
        for &i in &rows[1..] {
            tie(&mut parent, rows[0], i);
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..records.len() {
        let group = root(&mut parent, i);
        groups.entry(group).or_default().push(i);
    }
    groups.into_values().filter(|g| g.len() > 1).collect()
}

/// A dose as a file writes it: as a number with a point, and its worth.
fn number(raw: &str) -> Option<(String, f64)> {
    let raw = domain::decimal(raw)?;
    let value = domain::parse_dose(&raw)?;
    Some((raw, value))
}

/// Whether a file holds text where a dose should be that is not a number.
fn unreadable_dose(header: &DicomHeader) -> bool {
    let top = header.value(tags::IMAGE_AND_FLUOROSCOPY_AREA_DOSE_PRODUCT);
    let inside = header.nested_doses.iter().map(String::as_str);
    top.into_iter()
        .chain(inside)
        .any(|raw| !raw.is_empty() && !raw.eq_ignore_ascii_case("NONE") && number(raw).is_none())
}

/// The dose-area product a file states: at the top level, or, if nothing above
/// zero is there, inside a sequence. Also tells which of the two it is. Values
/// inside sequences that disagree with each other are not one image's dose.
fn recorded_dose(header: &DicomHeader) -> Option<(String, f64, bool)> {
    let read = |raw, nested| number(raw).map(|(raw, value)| (raw, value, nested));
    let top = header
        .value(tags::IMAGE_AND_FLUOROSCOPY_AREA_DOSE_PRODUCT)
        .and_then(|raw| read(raw, false));
    if top.as_ref().is_some_and(|(_, value, _)| *value > 0.0) {
        return top;
    }
    let mut inside = header
        .nested_doses
        .iter()
        .filter_map(|raw| read(raw, true))
        .filter(|(_, value, _)| *value > 0.0);
    match inside.next() {
        Some(first) if inside.all(|(_, value, _)| value == first.1) => Some(first),
        _ => top,
    }
}

/// Adds a study's rows to the sheet: one, or one for each name its exams have.
fn add_rows(
    judged: Judged,
    decided: Decided,
    report: &mut ScanReport,
    records: &mut Vec<StudyRecord>,
) {
    let Judged {
        mut study,
        mut images,
        radiographs,
        silent,
        proven,
        set_aside: _,
        says_more,
        date,
        age,
        contradictory,
        name,
        mixed_names,
    } = judged;
    let Decided {
        units,
        doubtful,
        unit: study_unit,
        basis,
        size_guessed,
        device_agrees,
        factors,
    } = decided;
    share_labels(&mut images, &mut study.undosed, &silent);
    let in_auto = for_matching(images.iter().zip(units.iter().copied()));
    let uniform = |unit| for_matching(images.iter().map(move |dose| (dose, unit)));
    let disagrees = none_agrees(&in_auto, &study.reported);
    let measured = images.iter().any(|dose| !dose.copy && dose.value > 0.0);
    // A screenshot's value counts only if no radiograph has one and the report
    // does not list the shots.
    let unreadable = study.unreadable_dose
        || study.unreadable_copy_dose
            && !measured
            && !study.reported.iter().any(|line| line.value > 0.0);
    // A unit that the user forces is certain: it is their choice.
    let forced = |unit| {
        let units = vec![unit; images.len()];
        list(&images, &study.reported, &units, &vec![false; images.len()])
    };
    let listed_dgycm2 = forced(DapUnit::DGyCm2);
    let listed_gym2 = forced(DapUnit::GyM2);
    // Such a value is highlighted like one in a doubtful unit.
    let marked: Vec<bool> = doubtful
        .iter()
        .zip(&factors)
        .map(|(&doubtful, factor)| doubtful || factor.is_some())
        .collect();
    let listed_auto = list(&images, &study.reported, &units, &marked);
    let proven_units: Vec<DapUnit> = [DapUnit::DGyCm2, DapUnit::GyM2]
        .into_iter()
        .filter(|&unit| proven.contains(&Some(unit)))
        .collect();
    let pairs = matching::pair(&in_auto, &study.reported, true);
    let indistinct_doses = indistinct(&images, &pairs.stated);
    let unrelated = !device_agrees
        && none_agrees(&uniform(DapUnit::DGyCm2), &study.reported)
        && none_agrees(&uniform(DapUnit::GyM2), &study.reported);

    // The pictures without a value, first taken first.
    let mut quiet: Vec<&Undosed> = silent.iter().map(|&place| &study.undosed[place]).collect();
    quiet.sort_by(|a, b| (&a.taken, &a.instance).cmp(&(&b.taken, &b.instance)));
    let order: Vec<Member> = listed_auto.iter().map(|&(member, _)| member).collect();
    let sorted = Sorted {
        images: images
            .iter()
            .map(|dose| Picture {
                label: &dose.label,
                event: &dose.event,
                taken: (&dose.taken.0, &dose.taken.1),
            })
            .collect(),
        silent: quiet
            .iter()
            .map(|picture| Picture {
                label: &picture.label,
                event: &picture.event,
                taken: (&picture.taken.0, &picture.taken.1),
            })
            .collect(),
        lines: &study.reported,
        line_of: &pairs.line_of,
        instead: &pairs.instead,
        pictured: &in_auto,
        order: &order,
        name: &name,
        general: &study.general,
    };
    // A dose of several shots, and values that may be of the same shots twice,
    // cannot be shared out between rows.
    let of_several_shots = radiographs && images.iter().any(|dose| dose.copy && dose.value > 0.0);
    let maybe_twice = unrelated
        && measured
        && (pairs.on_image.iter().zip(&study.reported))
            .any(|(&on_image, line)| !on_image && line.value > 0.0);
    // A line of the report is that of a picture if it agrees in either unit: the unit chosen must not change how many
    // shots there were. Rows count their own lines, which works only if the chosen unit pairs as many as any.
    let unmatched =
        |listed: &[(Member, Dap)]| listed.iter().filter(|(_, dap)| dap.from_report).count();
    let report_only_lines = unmatched(&listed_dgycm2)
        .min(unmatched(&listed_gym2))
        .min(unmatched(&listed_auto));
    let uncounted = unmatched(&listed_auto) != report_only_lines;
    let rows = if of_several_shots || maybe_twice || uncounted {
        Rows::whole(&sorted)
    } else {
        rows::split(&sorted)
    };

    // What one file shows goes to its row; to every row if none of them has it.
    let count = rows.names.len();
    let mut entrance = vec![false; count];
    let mut unread = vec![false; count];
    for (dose, &row) in images.iter().zip(&rows.images) {
        entrance[row] |= dose.entrance;
        unread[row] |= dose.unreadable;
    }
    for (picture, &row) in quiet.iter().zip(&rows.silent) {
        entrance[row] |= picture.entrance;
        unread[row] |= picture.unreadable;
    }
    let shared_out = |in_study: bool, mut of_rows: Vec<bool>| {
        if !in_study {
            of_rows.fill(false);
        } else if !of_rows.contains(&true) {
            of_rows.fill(true);
        }
        of_rows
    };
    let entrance = shared_out(study.has_entrance_dose, entrance);
    let unread = shared_out(unreadable, unread);
    // Every picture's irradiation, also of those that are no shot of their own.
    let mut row_of_event: HashMap<&str, usize> = HashMap::new();
    let image_events = images.iter().zip(&rows.images);
    let quiet_events = quiet.iter().zip(&rows.silent);
    let line_events = study.reported.iter().zip(&rows.lines);
    for (event, &row) in image_events
        .map(|(dose, row)| (&dose.event, row))
        .chain(quiet_events.map(|(picture, row)| (&picture.event, row)))
        .chain(line_events.map(|(line, row)| (&line.event, row)))
    {
        row_of_event.entry(event).or_insert(row);
    }
    // One irradiation is on one row, or it would look as if it had been saved twice.
    let mut reported_events = vec![BTreeSet::new(); count];
    for event in study
        .reported
        .iter()
        .map(|line| &line.event)
        .filter(|event| !event.is_empty())
    {
        reported_events[row_of_event[event.as_str()]].insert(event.clone());
    }
    let mut pictured_events = vec![BTreeSet::new(); count];
    for event in images
        .iter()
        .filter(|dose| !dose.copy)
        .map(|dose| &dose.event)
        .chain(study.undosed.iter().filter(|p| !p.copy).map(|p| &p.event))
        .filter(|event| !event.is_empty())
    {
        let row = row_of_event.get(event.as_str()).copied().unwrap_or(0);
        pictured_events[row].insert(event.clone());
    }

    let events = pictured_events.into_iter().zip(reported_events);
    for (row, (name, (pictured_events, reported_events))) in
        rows.names.iter().zip(events).enumerate()
    {
        let here: Vec<(usize, &Dose)> = images
            .iter()
            .enumerate()
            .filter(|&(i, _)| rows.images[i] == row)
            .collect();
        let lines_here: Vec<&ReportDose> = study
            .reported
            .iter()
            .zip(&rows.lines)
            .filter(|&(_, &of)| of == row)
            .map(|(line, _)| line)
            .collect();
        let values = |listed: &[(Member, Dap)]| -> Vec<Dap> {
            listed
                .iter()
                .filter(|(member, _)| {
                    row == match *member {
                        Member::Image(i) => rows.images[i],
                        Member::Line(r) => rows.lines[r],
                    }
                })
                .map(|(_, dap)| dap.clone())
                .collect()
        };
        let daps_dgycm2 = values(&listed_dgycm2);
        let daps_gym2 = values(&listed_gym2);
        let daps_auto = values(&listed_auto);
        let first_valued = here.iter().find(|(_, dose)| dose.value != 0.0);
        let auto_unit = first_valued.map_or(study_unit, |&(i, _)| units[i]);
        let auto_basis = basis.filter(|_| first_valued.is_some());
        let size_guessed = size_guessed && first_valued.is_some();
        let unreadable_dose = unread[row];
        let no_dose = !unreadable_dose
            && here.iter().all(|(_, dose)| dose.value <= 0.0)
            && lines_here.iter().all(|line| line.value <= 0.0);
        let nested_dose = here.iter().any(|(_, dose)| dose.nested);
        let unit_uncertain = here.iter().any(|&(i, _)| doubtful[i]);
        let device_factor = here.iter().find_map(|&(i, _)| factors[i]);
        let entrance_only = daps_dgycm2.is_empty() && entrance[row];
        let without_value = rows.silent.iter().filter(|&&of| of == row).count();
        let report_only = study.report_only || radiographs && here.is_empty() && without_value == 0;
        let report_lines = if rows.whole {
            report_only_lines
        } else {
            daps_auto.iter().filter(|dap| dap.from_report).count()
        };
        let pictured = here
            .iter()
            .filter(|(_, dose)| !(dose.copy && radiographs))
            .count();
        let images_taken = images_taken(pictured, without_value, report_lines, unrelated);

        report.studies_without_type += usize::from(name.is_empty());
        report.no_dose_studies += usize::from(no_dose);
        report.nested_dose_studies += usize::from(nested_dose);
        report.unreadable_dose_studies += usize::from(unreadable_dose);
        report.contradictory_studies += usize::from(contradictory);
        report.unit_uncertain_studies += usize::from(unit_uncertain);
        report.size_guessed_studies += usize::from(size_guessed);
        report.device_factor_studies += usize::from(device_factor.is_some());
        report.unit_doubt_dgycm2 += usize::from(proven_units.contains(&DapUnit::GyM2));
        report.unit_doubt_gym2 += usize::from(proven_units.contains(&DapUnit::DGyCm2));
        report.report_disagrees += usize::from(disagrees);
        report.entrance_only_studies += usize::from(entrance_only);
        report.report_only_studies += usize::from(report_only);
        report.from_reports_dgycm2.add(&daps_dgycm2);
        report.from_reports_gym2.add(&daps_gym2);
        let suspicious = |daps: &[Dap]| usize::from(daps.iter().any(|dap| dap.suspicious));
        report.suspicious_as_dgycm2 += suspicious(&daps_dgycm2);
        report.suspicious_as_gym2 += suspicious(&daps_gym2);
        report.suspicious_auto += suspicious(&daps_auto);
        report.from_reports_auto.add(&daps_auto);
        records.push(StudyRecord {
            date: domain::format_date(&date),
            age,
            exam_type: name.write(false),
            sort_date: date.clone(),
            daps_dgycm2,
            daps_gym2,
            daps_auto,
            entrance_only,
            report_only,
            unread_report: study.unread_report,
            proven_units: proven_units.clone(),
            auto_unit,
            auto_basis,
            size_guessed,
            report_disagrees: disagrees,
            no_dose,
            nested_dose,
            unreadable_dose,
            shots: shots(here.iter().map(|&(_, dose)| dose), &lines_here),
            images_taken,
            contradictory,
            mixed_names: rows.whole && mixed_names,
            indistinct_doses: indistinct_doses && !here.is_empty(),
            report_conflict: pairs.contradict || says_more,
            reported_events,
            pictured_events,
            unit_uncertain,
            device_factor,
        });
    }
}

/// A study with what its own dose report says about its images' unit.
struct Judged {
    study: Study,
    images: Vec<Dose>,
    /// Screenshots whose dose is not listed, with the unit the report proves.
    set_aside: Vec<(Dose, Option<DapUnit>)>,
    /// One of them states more than the report's lines add up to.
    says_more: bool,
    /// Whether it has a radiograph.
    radiographs: bool,
    /// The shots known only from pictures without a value, each by the place of
    /// one of them.
    silent: Vec<usize>,
    /// For each image, the unit that the study's report proves for its device.
    proven: Vec<Option<DapUnit>>,
    date: String,
    age: Option<AgeGroup>,
    contradictory: bool,
    name: Name,
    mixed_names: bool,
}

/// How automatic mode reads one study.
struct Decided {
    /// The unit of each image.
    units: Vec<DapUnit>,
    /// Whether that unit is not certain: the standard is all there is for it,
    /// although a report that may speak for its device shows Gy·m².
    doubtful: Vec<bool>,
    /// The unit of the first image that it matters to.
    unit: DapUnit,
    /// Why that one; `None` if no value would differ in the other unit.
    basis: Option<UnitBasis>,
    /// Some value is read as Gy·m² on the size of the numbers alone.
    size_guessed: bool,
    /// Some report of one of its devices has agreed with its pictures.
    device_agrees: bool,
    /// For each image, the `device_factor` of the device that made it.
    factors: Vec<Option<i32>>,
}

/// How many of the report's `doses` the pictures stand for.
fn agreed(pictures: &[Pictured], doses: &[ReportDose], settled: bool) -> usize {
    let listed = matching::listing(pictures, doses, settled);
    let unmatched = |source: &&Source| matches!(source, Source::Report(_));
    doses.len() - listed.iter().filter(unmatched).count()
}

/// Whether a screenshot states more than all the report's lines add up to. Such
/// a report may lack shots, and only the screenshot that is left aside says so.
fn states_more(copy: &Dose, report: &[ReportDose]) -> bool {
    let total: f64 = report.iter().map(|line| line.value).sum();
    let steps: f64 = report.iter().map(|line| line.step).sum();
    // It is read in whichever unit brings it closer to that sum.
    let far = |unit: DapUnit| (unit.in_gym2(copy.value) / total).ln().abs();
    let unit = if far(DapUnit::DGyCm2) <= far(DapUnit::GyM2) {
        DapUnit::DGyCm2
    } else {
        DapUnit::GyM2
    };
    let (value, step) = (unit.in_gym2(copy.value), unit.in_gym2(copy.step));
    let rounding = (0.5001 * (step + steps)).min(0.06 * value);
    copy.value > 0.0 && value - total > rounding.max(0.005 * value)
}

/// The unit in which the images agree with more of their dose report.
fn judge(images: &[&Dose], reported: &[ReportDose]) -> Option<DapUnit> {
    // Zero, and a value no single exposure gives, show nothing.
    let telling: Vec<ReportDose> = reported
        .iter()
        .filter(|dose| domain::report_dose_proves_unit(dose.value))
        .cloned()
        .collect();
    // Only the values are evidence: by time or identifier the two would agree
    // in either unit.
    let in_unit = |unit| {
        let pictures = for_matching(images.iter().map(|&dose| (dose, unit)));
        agreed(&pictures, &telling, false)
    };
    match in_unit(DapUnit::DGyCm2).cmp(&in_unit(DapUnit::GyM2)) {
        std::cmp::Ordering::Greater => Some(DapUnit::DGyCm2),
        std::cmp::Ordering::Less => Some(DapUnit::GyM2),
        std::cmp::Ordering::Equal => None,
    }
}

/// For each image, the unit that the study's dose report proves for the device
/// that made it. Each device's images are judged on their own, as two devices
/// may write different units.
fn judge_devices(images: &[Dose], reported: &[ReportDose]) -> Vec<Option<DapUnit>> {
    let mut of_device: HashMap<&Device, Vec<usize>> = HashMap::new();
    for (place, dose) in images.iter().enumerate() {
        of_device.entry(&dose.device).or_default().push(place);
    }
    let mut proven = vec![None; images.len()];
    if of_device.len() <= MAX_DEVICES {
        for places in of_device.values() {
            let group: Vec<&Dose> = places.iter().map(|&place| &images[place]).collect();
            let shown = judge(&group, reported);
            for &place in places {
                proven[place] = shown;
            }
        }
    }
    proven
}

/// The report states doses and, read as the `pictures` are, not one is that of a
/// saved image.
fn none_agrees(pictures: &[Pictured], reported: &[ReportDose]) -> bool {
    let stated: Vec<ReportDose> = reported
        .iter()
        .filter(|dose| dose.value != 0.0)
        .cloned()
        .collect();
    !pictures.is_empty() && !stated.is_empty() && agreed(pictures, &stated, true) == 0
}

/// By which power of ten a picture's value, read as dGy·cm², is that of the
/// report's line: 0 if they agree, -5 if the picture's is in Gy·m². `None` if
/// it is no such multiple.
fn power_of_ten(picture: &Pictured, line: &ReportDose) -> Option<i32> {
    (-5..=5).find(|&power| {
        let by = 10f64.powi(-power);
        let value = picture.value * by;
        matching::close(value, picture.step * by, line.value, line.step)
            || (value - line.value).abs() <= 0.005 * line.value
    })
}

/// The devices whose pictures differ from their dose reports by a power of ten
/// in every comparison, and by which. Such a device may write another unit,
/// also in the exams that have no report. Like a unit, this is only said of a
/// device that the files name.
fn device_factors(studies: &[Judged]) -> HashMap<&Device, i32> {
    let mut found: HashMap<&Device, BTreeSet<i32>> = HashMap::new();
    for judged in studies {
        let read_in = |unit| for_matching(judged.images.iter().map(move |dose| (dose, unit)));
        let reported = &judged.study.reported;
        // The pictures that hold the screening and its shot added up: they
        // agree with the report, although not with the shot's own line.
        let summed = |unit| matching::pair(&read_in(unit), reported, true).instead;
        let (sum_dgycm2, sum_gym2) = (summed(DapUnit::DGyCm2), summed(DapUnit::GyM2));
        let pictures = read_in(DapUnit::DGyCm2);
        for (i, r) in matching::tied(&pictures, reported) {
            let dose = &judged.images[i];
            let named = dose.device[1..].iter().any(|part| !part.is_empty());
            let power = match () {
                _ if sum_dgycm2[i].is_some() => Some(0),
                _ if sum_gym2[i].is_some() => Some(-5),
                _ => power_of_ten(&pictures[i], &reported[r]),
            };
            if named
                && !dose.copy
                && let Some(power) = power
            {
                found.entry(&dose.device).or_default().insert(power);
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(device, powers)| {
            // One agreement, in either unit, and it is not the device's habit.
            let only = powers.first().copied().filter(|_| powers.len() == 1)?;
            (only != 0 && only != -5).then_some((device, only))
        })
        .collect()
}

/// The unit automatic mode reads each study's images in, and why.
///
/// A study's own report decides. Without one, the reports of the same device's
/// other studies do, if they agree with each other and the files name the device
/// by model, station or serial number. Otherwise the standard does, unless the
/// values of the device (or, unnamed, of its maker) would then be impossibly
/// small and no report has shown dGy·cm².
fn decide_units(studies: &[Judged]) -> Vec<Decided> {
    // Per device: the units its reports have shown and every value it wrote.
    let mut devices: HashMap<&Device, (Vec<DapUnit>, Vec<&str>)> = HashMap::new();
    for judged in studies {
        let aside = judged.set_aside.iter().map(|(dose, unit)| (dose, unit));
        for (dose, &proven) in judged.images.iter().zip(&judged.proven).chain(aside) {
            let (shown, raws) = devices.entry(&dose.device).or_default();
            if let Some(unit) = proven
                && !shown.contains(&unit)
            {
                shown.push(unit);
            }
            raws.push(&dose.raw);
        }
    }
    let devices: HashMap<&Device, (DapUnit, UnitBasis, bool, bool)> = devices
        .into_iter()
        .map(|(device, (shown, raws))| {
            let dgycm2 = shown.contains(&DapUnit::DGyCm2);
            let gym2 = shown.contains(&DapUnit::GyM2);
            // Without a model, a station name or a serial number the files may
            // come from any number of devices of that maker: no exam's report
            // speaks for the others. The size of all their numbers still does.
            let named = device[1..].iter().any(|part| !part.is_empty());
            let (unit, basis) = match (dgycm2, gym2) {
                (true, false) if named => (DapUnit::DGyCm2, UnitBasis::Device),
                (false, true) if named => (DapUnit::GyM2, UnitBasis::Device),
                (false, _) if domain::only_gym2_fits(raws.iter().copied()) => {
                    (DapUnit::GyM2, UnitBasis::Size)
                }
                _ => (DapUnit::DGyCm2, UnitBasis::Standard),
            };
            let uncertain = unit == DapUnit::DGyCm2 && gym2;
            (device, (unit, basis, dgycm2 || gym2, uncertain))
        })
        .collect();
    let factored = device_factors(studies);
    // Zero is zero in any unit: there is nothing to have decided.
    let matters = |dose: &Dose| dose.value != 0.0;
    studies
        .iter()
        .map(|judged| {
            // Each picture: its unit, why, whether that is doubtful, and whether
            // reports of its device have ever agreed with a picture.
            let read: Vec<(DapUnit, UnitBasis, bool, bool)> = judged
                .images
                .iter()
                .zip(&judged.proven)
                .map(|(dose, &proven)| {
                    let (unit, basis, agrees, uncertain) = devices[&dose.device];
                    match proven {
                        Some(unit) => (unit, UnitBasis::Report, false, agrees),
                        None => (unit, basis, matters(dose) && uncertain, agrees),
                    }
                })
                .collect();
            // An exam counts once, as its first picture that a unit matters to.
            let first = judged.images.iter().position(matters);
            let by_size = |(dose, read): (&Dose, &(DapUnit, UnitBasis, bool, bool))| {
                matters(dose) && read.1 == UnitBasis::Size
            };
            Decided {
                unit: read
                    .get(first.unwrap_or(0))
                    .map_or(DapUnit::DGyCm2, |read| read.0),
                basis: first.map(|place| read[place].1),
                size_guessed: judged.images.iter().zip(&read).any(by_size),
                device_agrees: read.iter().any(|read| read.3),
                units: read.iter().map(|read| read.0).collect(),
                doubtful: read.iter().map(|read| read.2).collect(),
                factors: judged
                    .images
                    .iter()
                    .map(|dose| {
                        let factor = factored.get(&dose.device).copied();
                        factor.filter(|_| !dose.copy && dose.value > 0.0)
                    })
                    .collect(),
            }
        })
        .collect()
}

fn header_uid(header: &DicomHeader) -> Option<&str> {
    header.value(tags::STUDY_INSTANCE_UID)
}

/// What the files have told so far. Nothing is decided before all are read.
#[derive(Default)]
struct Found {
    studies: Vec<Study>,
    by_key: HashMap<Key, usize>,
    /// Dose reports by study, kept apart until every image is seen, so that a
    /// report found first does not change the order of the studies.
    reports: Vec<(String, Vec<ReportFile>)>,
    report_keys: HashMap<String, usize>,
    /// Studies with images of CT, MR, ultrasound or nuclear medicine.
    other_procedures: HashSet<String>,
}

/// What makes files one exam.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Key {
    /// `StudyInstanceUID`.
    Study(String),
    /// `SeriesInstanceUID`, of a file that names no study.
    Series(String),
    /// Folder, date and manufacturer, of a file that names neither.
    Folder(PathBuf, String, String),
}

/// One dose report, as far as its study needs it.
struct ReportFile {
    /// What the descriptions of the whole study state.
    general: Stated,
    /// Content date and time and SOP Instance UID: the order in which the
    /// reports of a study were written.
    written: (String, String, String),
    said: Said,
    /// What its protocol or descriptions call the exam.
    name: Name,
    doses: Vec<ReportDose>,
    unread: bool,
    path: PathBuf,
}

/// Keep what a dose report says, with what its header tells of the exam in
/// case no image of it was saved.
fn add_report(path: &Path, header: &DicomHeader, dose_report: DoseReport, found: &mut Found) {
    let uid = header_uid(header).unwrap_or_default().to_string();
    let index = *found.report_keys.entry(uid.clone()).or_insert_with(|| {
        found.reports.push((uid, Vec::new()));
        found.reports.len() - 1
    });

    let text = |tag| header.value(tag).unwrap_or("").to_string();
    let date = text(tags::STUDY_DATE);
    // A report's series is the report itself: its protocol says what was done.
    let protocol = Some(dose_report.protocol.as_str()).filter(|name| !name.is_empty());
    let texts = DESCRIPTION_TAGS.map(|tag| {
        if tag == tags::SERIES_DESCRIPTION {
            protocol
        } else {
            header.value(tag)
        }
    });
    let written = (
        text(tags::CONTENT_DATE),
        text(tags::CONTENT_TIME),
        text(tags::SOP_INSTANCE_UID),
    );
    found.reports[index].1.push(ReportFile {
        said: Said {
            origin: Origin::Report,
            date,
            age: stated_age(header),
            birth: birth_date(header),
            taken: (written.0.clone(), written.1.clone(), 0, written.2.clone()),
        },
        written,
        general: names::study_wide(&DESCRIPTION_TAGS.map(|tag| header.value(tag))),
        name: names::of_file(&texts),
        doses: dose_report.doses,
        unread: dose_report.unread,
        path: path.to_path_buf(),
    });
}

/// Give each study what its dose reports say, in the order in which they were
/// written. A study with no saved image is listed from them, unless it is known
/// to be another kind of procedure.
fn attach_reports(
    found: &mut Found,
    report: &mut ScanReport,
    cancel: &AtomicBool,
) -> Result<(), Cancelled> {
    for (uid, mut files) in std::mem::take(&mut found.reports) {
        check(cancel)?;
        // Reports that do not say when they were written go by all that they
        // state, never by their file names. The irradiation identifier comes
        // before the value: identifiers tend to follow the order of the shots.
        files.sort_by_cached_key(|file| {
            let doses = file.doses.iter().map(|dose| {
                (
                    dose.started.clone(),
                    dose.event.clone(),
                    dose.value.to_bits(),
                    dose.digits,
                    dose.step.to_bits(),
                )
            });
            (file.written.clone(), doses.collect::<Vec<_>>())
        });
        let index = match found.by_key.get(&Key::Study(uid.clone())) {
            Some(&index) => index,
            None if found.other_procedures.contains(&uid) => {
                report.other_procedure_reports += files.len() as u64;
                continue;
            }
            None => {
                found.studies.push(Study {
                    key: Some(Key::Study(uid)),
                    report_only: true,
                    ..Study::default()
                });
                found.studies.len() - 1
            }
        };
        let study = &mut found.studies[index];
        for file in files {
            study.take_name(file.name, Origin::Report, file.said.taken.clone());
            study.general.add(&file.general);
            study.said.push(file.said);
            let added = dose_report::add_report(&mut study.reported, file.doses);
            if file.unread || !added {
                study.unread_report = true;
                report.note_unread(Some(&file.path));
            }
            study.report_file.get_or_insert(file.path);
        }
    }
    Ok(())
}

/// Date and time of day of the acquisition, without the zeros a fraction of a
/// second ends in; from AcquisitionDateTime where only that has a time.
fn acquisition(header: &DicomHeader) -> (String, String) {
    let text = |tag| header.value(tag).unwrap_or("");
    let time = text(tags::ACQUISITION_TIME);
    if time.is_empty()
        && let Some((day, time)) = dose_report::moment(text(tags::ACQUISITION_DATE_TIME))
        && !time.is_empty()
    {
        return (day, time);
    }
    (
        text(tags::ACQUISITION_DATE).to_string(),
        dose_report::trimmed(time),
    )
}

/// When a file was made: acquisition (or else content) date and time, instance
/// number and SOP Instance UID.
fn taken(header: &DicomHeader) -> (String, String, u64, String) {
    let (mut date, mut time) = acquisition(header);
    let text = |tag| header.value(tag).unwrap_or("").to_string();
    if date.is_empty() {
        date = text(tags::CONTENT_DATE);
    }
    if time.is_empty() {
        time = dose_report::trimmed(&text(tags::CONTENT_TIME));
    }
    let number = header.value(tags::INSTANCE_NUMBER);
    (
        date,
        time,
        number.and_then(|n| n.parse().ok()).unwrap_or(0),
        text(tags::SOP_INSTANCE_UID),
    )
}

/// When an exam began: the earliest date and time that its files give. A file
/// that names no time counts as the latest.
fn began(said: &[Said]) -> (bool, String, String) {
    said.iter()
        .map(|file| {
            let (date, time, ..) = &file.taken;
            (time.is_empty(), date.clone(), time.clone())
        })
        .min()
        .unwrap_or((true, String::new(), String::new()))
}

/// The value most of the items have; of equally common ones, the one whose
/// smallest key is smallest.
fn most_common<V: PartialEq, K: Ord>(items: impl Iterator<Item = (V, K)>) -> Option<V> {
    let mut found: Vec<(V, usize, K)> = Vec::new();
    for (value, key) in items {
        match found.iter_mut().find(|(known, ..)| *known == value) {
            Some((_, count, first)) => {
                *count += 1;
                if key < *first {
                    *first = key;
                }
            }
            None => found.push((value, 1, key)),
        }
    }
    found
        .into_iter()
        .min_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)))
        .map(|(value, ..)| value)
}

/// The date of an exam: the real one that most of its radiographs carry, else
/// most of its other files, the dose reports included; of equally common ones
/// the earlier. With no real date at all, the commonest text there is. Also
/// tells whether its files name different days.
fn exam_date(said: &[Said]) -> (String, bool) {
    let dated: Vec<(Origin, &str, Option<String>)> = said
        .iter()
        .filter(|file| !file.date.is_empty())
        .map(|file| {
            (
                file.origin,
                file.date.as_str(),
                domain::real_date(&file.date),
            )
        })
        .collect();
    let pick = |radiographs: bool, real: bool| {
        most_common(
            dated
                .iter()
                .filter(|(origin, _, day)| {
                    (!radiographs || *origin == Origin::Radiograph) && (!real || day.is_some())
                })
                .map(|(_, raw, day)| (*raw, (day.as_deref().unwrap_or(raw), *raw))),
        )
    };
    let date = pick(true, true)
        .or_else(|| pick(false, true))
        .or_else(|| pick(false, false))
        .unwrap_or("")
        .to_string();
    // Sorted, so a month sits right before its days: those are not two dates.
    let days: BTreeSet<&str> = dated
        .iter()
        .filter_map(|(.., day)| day.as_deref())
        .collect();
    let differ = days
        .iter()
        .zip(days.iter().skip(1))
        .any(|(a, b)| !b.starts_with(a));
    (date, differ)
}

/// The age group of an exam: the one most of its radiographs give, else most of
/// its other files; of equally common ones that of the earliest acquisition.
/// Also tells whether its files give different groups.
fn exam_age(said: &[Said]) -> (Option<AgeGroup>, bool) {
    let pick = |radiographs: bool| {
        most_common(
            said.iter()
                .filter(|file| !radiographs || file.origin == Origin::Radiograph)
                // A file that names no time counts as the latest.
                .filter_map(|file| {
                    let age = file.age?;
                    Some((age, (file.taken.1.is_empty(), &file.taken, age.column())))
                }),
        )
    };
    let age = pick(true).or_else(|| pick(false));
    let differ = said
        .iter()
        .any(|file| file.age.is_some() && file.age != age);
    (age, differ)
}

/// The age group of an exam whose files state no age, from the date of birth:
/// only if all files that give one give the same, and it makes the patient at
/// most 120. (19000101 often stands for an unknown date.)
fn age_from_birth(said: &[Said], date: &str) -> Option<AgeGroup> {
    let mut births = said
        .iter()
        .map(|file| &file.birth)
        .filter(|birth| !birth.is_empty());
    let birth = births.next()?;
    if births.any(|other| other != birth) {
        return None;
    }
    let birth = domain::real_date(birth)?;
    let years = domain::years_between(&birth, &domain::real_date(date)?)?;
    (years <= 120).then(|| AgeGroup::from_age(years))
}

fn stated_age(header: &DicomHeader) -> Option<AgeGroup> {
    let age = header.value(tags::PATIENT_AGE).and_then(domain::parse_age);
    age.map(AgeGroup::from_age)
}

fn birth_date(header: &DicomHeader) -> String {
    domain::day_key(header.value(tags::PATIENT_BIRTH_DATE).unwrap_or(""))
}

fn add_file(path: &Path, header: &DicomHeader, found: &mut Found, report: &mut ScanReport) {
    // The index of a disc is no image.
    if header.directory {
        report.skip("DICOMDIR");
        return;
    }
    let modality = header.value(tags::MODALITY).unwrap_or("").to_uppercase();
    if !modality.is_empty() && !XRAY_MODALITIES.contains(&modality.as_str()) {
        report.skip(&modality);
        if let Some(uid) = header_uid(header)
            && OTHER_IMAGING_MODALITIES.contains(&modality.as_str())
        {
            found.other_procedures.insert(uid.to_string());
        }
        if recorded_dose(header).is_some_and(|(_, value, _)| value > 0.0) {
            report.other_with_dose += 1;
            let date = header.value(tags::STUDY_DATE).unwrap_or("");
            report.other_with_dose_dates.insert(date.to_string());
        }
        return;
    }

    let date = header.value(tags::STUDY_DATE).unwrap_or("");
    let key = match header_uid(header) {
        Some(uid) => Key::Study(uid.to_string()),
        None => {
            report.files_without_uid += 1;
            match header.value(tags::SERIES_INSTANCE_UID) {
                Some(series) => Key::Series(series.to_string()),
                None => Key::Folder(
                    path.parent().unwrap_or(path).to_path_buf(),
                    date.to_string(),
                    header.value(tags::MANUFACTURER).unwrap_or("").to_string(),
                ),
            }
        }
    };

    let index = *found.by_key.entry(key.clone()).or_insert_with(|| {
        found.studies.push(Study {
            key: Some(key),
            ..Study::default()
        });
        found.studies.len() - 1
    });
    let study = &mut found.studies[index];
    let class = header.value(tags::SOP_CLASS_UID).unwrap_or("");
    let copy = not_a_radiograph(class);
    let origin = if copy {
        Origin::Picture
    } else {
        Origin::Radiograph
    };
    study.said.push(Said {
        origin,
        date: date.to_string(),
        age: stated_age(header),
        birth: birth_date(header),
        taken: taken(header),
    });
    // A report's title is not the name of an exam, with a modality or without.
    let mut label = Label::default();
    if !dose_report::is_structured_report(header) {
        let texts = DESCRIPTION_TAGS.map(|tag| header.value(tag));
        study.take_name(names::of_file(&texts), origin, taken(header));
        study.general.add(&names::study_wide(&texts));
        label = names::label(&texts, header.value(tags::VIEW_POSITION));
    }
    let entrance = header
        .first(&[tags::ENTRANCE_DOSE_INM_GY, tags::ENTRANCE_DOSE])
        .is_some();

    // Only a time that says the second tells one shot from another.
    let (day, time) = acquisition(header);
    let acquired = if to_the_second(&time) {
        format!("{day} {time}")
    } else {
        String::new()
    };
    let text = |tag| header.value(tag).unwrap_or("").to_string();
    let event = text(tags::IRRADIATION_EVENT_UID);
    // Text that is not a number has nothing to export, but must not go unsaid.
    let dose = recorded_dose(header);
    let unreadable =
        dose.as_ref().is_none_or(|(_, value, _)| *value <= 0.0) && unreadable_dose(header);
    if unreadable {
        study.unreadable_dose |= !copy;
        study.unreadable_copy_dose |= copy;
    }
    if let Some((raw, value, nested)) = dose {
        let (date, time, number, instance) = taken(header);
        study.doses.push(Dose {
            taken: (date, time, number),
            acquired,
            step: matching::last_place(&raw),
            raw,
            value,
            nested,
            event,
            instance,
            copy,
            device: DEVICE_TAGS.map(|tag| text(tag).chars().take(MAX_DEVICE_TEXT).collect()),
            label,
            entrance,
            unreadable,
        });
    } else {
        let (date, time, number, instance) = taken(header);
        study.undosed.push(Undosed {
            event,
            acquired,
            instance,
            copy,
            taken: (date, time, number),
            label,
            entrance,
            unreadable,
        });
    }
    study.has_entrance_dose |= entrance;
}
