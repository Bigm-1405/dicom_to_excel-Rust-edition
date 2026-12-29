//! Application state and layout.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::TryRecvError;

use directories::UserDirs;
use eframe::egui::style::ScrollStyle;
use eframe::egui::{
    self, Align, Button, CollapsingHeader, ComboBox, Context, DragValue, Frame, Grid, Id, Key,
    Label, Layout, Margin, Modal, ProgressBar, RichText, ScrollArea, TextEdit, TextStyle, Theme,
    Ui,
};
use serde::{Deserialize, Serialize};

use super::about;
use super::table;
use super::theme::{self, ThemeChoice};
use super::worker::{self, ExportError, Job, JobKind, Message, Picker, Picking};
use crate::cli::{DEFAULT_OUTPUT, GuiOverrides};
use crate::debug_dump::DebugDump;
use crate::domain::{AGE_LABELS, DapChoice, DapUnit, DapValues, exam_type_for};
use crate::excel::{SaveError, SaveOutcome};
use crate::i18n::{ExcelLang, Lang, UiLang};
use crate::platform;
use crate::scan::{Cancelled, FromReports, ScanProgress, ScanReport, ScanResult, StudyRecord};
use crate::summary::{self, AgeCounts, DateRange, Period, SummaryTable};

/// Remembered between sessions. Paths are deliberately left out: folder and
/// file names can carry patient names.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ui_lang: Lang,
    pub excel_lang: Lang,
    /// Whether the summary counts by month or by day.
    pub group_by: Period,
    pub theme: ThemeChoice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Summary,
    Logs,
    Debug,
}

/// Something that happened, kept as data so it follows the interface language.
#[derive(Debug, Clone)]
enum LogEvent {
    Scanning(String),
    ScanDone {
        files: u64,
        studies: usize,
        skipped: u64,
        secs: f64,
    },
    Warnings(Box<ScanReport>, DapChoice),
    /// Skipped files by modality.
    Skipped(BTreeMap<String, u64>),
    DoseReports {
        files: u64,
        added: FromReports,
        report_only: usize,
    },
    ChecksToReview(usize),
    NoStudies,
    ScanCancelled,
    Exporting(usize),
    Saved {
        path: String,
        rows: usize,
    },
    Locked {
        requested: String,
        cause: String,
    },
    SavedAlternate {
        path: String,
        rows: usize,
    },
    NotAFolder(String),
    DicomTarget(String),
    FolderTarget(String),
    SpecialTarget(String),
    Failed(String),
    OpenFailed(String),
    WorkerFailed,
}

impl LogEvent {
    fn text(&self, ui: UiLang) -> String {
        match self {
            LogEvent::Scanning(path) => ui.scanning_path(path),
            LogEvent::ScanDone {
                files,
                studies,
                skipped,
                secs,
            } => ui.scan_done(*files, *studies, *skipped, *secs),
            LogEvent::Warnings(report, unit) => report.warnings(ui, *unit).join("\n"),
            LogEvent::Skipped(counts) => ui.skipped_modalities(counts),
            LogEvent::DoseReports {
                files,
                added,
                report_only,
            } => ui.dose_reports(*files, *added, *report_only),
            LogEvent::ChecksToReview(n) => ui.checks_to_review(*n),
            LogEvent::NoStudies => format!("{} {}", ui.no_studies(), ui.no_studies_tip()),
            LogEvent::ScanCancelled => ui.scan_cancelled().to_string(),
            LogEvent::Exporting(n) => ui.exporting_studies(*n),
            LogEvent::Saved { path, rows } => ui.saved(path, *rows),
            LogEvent::Locked { requested, cause } => ui.locked(requested, cause),
            LogEvent::SavedAlternate { path, rows } => ui.saved_alternate(path, *rows),
            LogEvent::NotAFolder(path) => ui.not_a_folder(path),
            LogEvent::DicomTarget(path) => ui.refuse_dicom_overwrite(path),
            LogEvent::FolderTarget(path) => ui.output_is_folder(path),
            LogEvent::SpecialTarget(path) => ui.output_not_a_file(path),
            LogEvent::Failed(detail) => ui.error(detail),
            LogEvent::OpenFailed(detail) => ui.open_folder_failed(detail),
            LogEvent::WorkerFailed => ui.worker_failed().to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Severity {
    Success,
    Warning,
    Error,
}

struct Banner {
    severity: Severity,
    events: Vec<LogEvent>,
    reveal: Option<PathBuf>,
}

struct Scanned {
    /// The source field as it was when the scan started.
    root: String,
    result: ScanResult,
    years: Vec<(String, usize)>,
    selected: BTreeSet<String>,
    /// Exam types found, by name, with their number of exams.
    types: Vec<(String, usize)>,
    /// Those ticked. Every scan starts with all of them, and the choice is not
    /// remembered: an old one must not leave exams out unnoticed.
    chosen_types: BTreeSet<String>,
    type_search: String,
    /// From / To, on top of the years and exam types.
    range: DateRange,
    /// How many studies they leave, and how many the range had to leave out
    /// for want of a date. Kept up to date by [`Scanned::recount`].
    picked: usize,
    undated: usize,
}

impl Scanned {
    /// The exam types to keep, or `None` while all are ticked.
    fn type_filter(&self) -> Option<&BTreeSet<String>> {
        (self.chosen_types.len() < self.types.len()).then_some(&self.chosen_types)
    }

    /// What the years and exam types leave, before the date range.
    fn ticked(&self) -> Vec<&StudyRecord> {
        let mut records = summary::filter_years(&self.result.records, &self.selected);
        if let Some(types) = self.type_filter() {
            summary::keep_types(&mut records, types);
        }
        records
    }

    /// What would be exported.
    fn records(&self) -> Vec<&StudyRecord> {
        let mut records = self.ticked();
        summary::limit_dates(&mut records, &self.range);
        records
    }

    fn recount(&mut self) {
        let mut records = self.ticked();
        let undated = summary::limit_dates(&mut records, &self.range);
        let picked = records.len();
        self.undated = undated;
        self.picked = picked;
    }

    /// Why nothing is left to show or export.
    fn why_empty(&self, t: UiLang) -> &'static str {
        if self.result.records.is_empty() {
            t.no_studies()
        } else if self.selected.is_empty() {
            t.summary_nothing_selected()
        } else if self.chosen_types.is_empty() {
            t.types_none_ticked()
        } else if self.type_filter().is_some() {
            t.filters_empty()
        } else {
            t.range_empty()
        }
    }

    fn selected_count(&self) -> usize {
        self.picked
    }
}

/// Figures for the Summary tab, rebuilt only when their inputs change.
struct SummaryView {
    studies: usize,
    table: Option<SummaryTable>,
    /// The same table counting images.
    images: Option<SummaryTable>,
    ages: AgeCounts,
}

/// A path shown as editable text. A path chosen in a dialog is kept as is, so
/// names that are not valid Unicode still work.
#[derive(Default)]
struct PathField {
    text: String,
    picked: Option<PathBuf>,
}

impl PathField {
    fn set(&mut self, path: PathBuf) {
        self.text = path.display().to_string();
        self.picked = Some(path);
    }

    fn path(&self) -> Option<PathBuf> {
        match &self.picked {
            Some(path) if path.display().to_string() == self.text => Some(path.clone()),
            _ => clean_path(&self.text),
        }
    }
}

fn home_dir() -> Option<PathBuf> {
    UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf())
}

/// Where a bare file name is saved. A GUI has no meaningful working directory
/// (it is `/` for macOS applications).
fn default_folder() -> PathBuf {
    UserDirs::new()
        .and_then(|dirs| dirs.document_dir().map(Path::to_path_buf))
        .filter(|dir| dir.is_dir())
        .or_else(home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Typed or pasted text as a path: trimmed, without the quotes Windows adds
/// with "Copy as path", with a leading `~` expanded.
fn clean_path(text: &str) -> Option<PathBuf> {
    let mut text = text.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text.strip_prefix(quote).and_then(|t| t.strip_suffix(quote)) {
            text = inner.trim();
        }
    }
    if text.is_empty() {
        return None;
    }
    if let Some(rest) = text.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with(['/', '\\']))
        && let Some(home) = home_dir()
    {
        return Some(home.join(rest.trim_start_matches(['/', '\\'])));
    }
    Some(PathBuf::from(text))
}

/// The workbook path for the output field: relative names go to the Documents
/// folder and `.xlsx` is added when missing.
fn output_path(field: &PathField) -> Option<PathBuf> {
    let mut path = field.path()?;
    if path.is_relative() {
        path = default_folder().join(path);
    }
    let is_xlsx = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"));
    if !is_xlsx && !path.is_dir() {
        let mut name = path.file_name()?.to_os_string();
        name.push(".xlsx");
        path.set_file_name(name);
    }
    Some(path)
}

pub struct App {
    settings: Settings,
    ui_lang: UiLang,
    excel_lang: ExcelLang,
    source: PathField,
    output: PathField,
    /// Output picked in the save dialog, which already asked about replacing.
    replace_confirmed: Option<PathBuf>,
    debug_enabled: bool,
    debug_count: u32,
    scan_root: String,
    scanned: Option<Scanned>,
    summary: Option<SummaryView>,
    debug_dump: Option<DebugDump>,
    debug_text: Option<(Lang, DapChoice, String)>,
    job: Option<Job>,
    progress: Option<ScanProgress>,
    picker: Option<Picker>,
    banner: Option<Banner>,
    log: Vec<LogEvent>,
    overwrite_prompt: Option<PathBuf>,
    /// Closing was asked for while a workbook was being written: the window
    /// closes once it is saved.
    close_after_export: bool,
    /// A setting changed and has not been written to disk yet.
    unsaved_settings: bool,
    about_open: bool,
    tab: Tab,
    /// Who decides the unit of the dose-area products in the files. Not
    /// remembered between sessions: a unit forced once must not stay in force
    /// unnoticed.
    dap_unit: DapChoice,
    group_by: Period,
    /// How many DAP values each exam exports. Not remembered between sessions:
    /// an old limit must never leave doses out unnoticed.
    dap_values: DapValues,
    /// The number in the field while every value is exported.
    dap_first: u32,
    /// Smoke test only: close the window after drawing this many more frames.
    frames_left: Option<u32>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, overrides: GuiOverrides) -> Self {
        theme::install(&cc.egui_ctx);
        let settings: Settings = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, eframe::APP_KEY))
            .unwrap_or_default();
        cc.egui_ctx.set_theme(settings.theme.preference());

        let mut output = PathField::default();
        output.set(default_folder().join(DEFAULT_OUTPUT));
        let mut app = App {
            ui_lang: UiLang(overrides.ui_lang.unwrap_or(settings.ui_lang)),
            excel_lang: ExcelLang(overrides.excel_lang.unwrap_or(settings.excel_lang)),
            dap_unit: overrides.dap_unit.unwrap_or_default(),
            group_by: overrides.group_by.unwrap_or(settings.group_by),
            dap_values: overrides.dap_values.unwrap_or_default(),
            dap_first: overrides.dap_values.and_then(DapValues::limit).unwrap_or(1),
            settings,
            source: PathField::default(),
            output,
            replace_confirmed: None,
            debug_enabled: false,
            debug_count: 10,
            scan_root: String::new(),
            scanned: None,
            summary: None,
            debug_dump: None,
            debug_text: None,
            job: None,
            progress: None,
            picker: None,
            banner: None,
            log: Vec::new(),
            overwrite_prompt: None,
            close_after_export: false,
            unsaved_settings: false,
            about_open: false,
            tab: Tab::Summary,
            frames_left: None,
        };
        if let Some(folder) = overrides.folder {
            app.source.set(folder);
            app.start_scan(&cc.egui_ctx);
        }
        app
    }

    // ── State used by tests and by the outside world ────────────────

    /// Quit after `frames` frames, once no work is running.
    pub fn close_after_frames(&mut self, frames: u32) {
        self.frames_left = Some(frames);
    }

    /// A scan, export or file dialog is in progress.
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.picker.is_some()
    }

    pub fn ui_lang(&self) -> UiLang {
        self.ui_lang
    }

    pub fn excel_lang(&self) -> ExcelLang {
        self.excel_lang
    }

    pub fn dap_unit(&self) -> DapChoice {
        self.dap_unit
    }

    pub fn group_by(&self) -> Period {
        self.group_by
    }

    pub fn dap_values(&self) -> DapValues {
        self.dap_values
    }

    pub fn theme_choice(&self) -> ThemeChoice {
        self.settings.theme
    }

    pub fn set_source_folder(&mut self, path: PathBuf) {
        self.source.set(path);
    }

    pub fn set_output_file(&mut self, path: PathBuf) {
        self.output.set(path);
    }

    /// Study counts per year found by the last scan.
    pub fn years(&self) -> Vec<(String, usize)> {
        self.scanned
            .as_ref()
            .map(|s| s.years.clone())
            .unwrap_or_default()
    }

    /// The most recent log lines, in the interface language.
    pub fn log_text(&self) -> String {
        self.log
            .iter()
            .map(|event| event.text(self.ui_lang))
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ── Actions ─────────────────────────────────────────────────────

    fn report(&mut self, severity: Severity, events: Vec<LogEvent>, reveal: Option<PathBuf>) {
        self.log.extend(events.iter().cloned());
        self.banner = Some(Banner {
            severity,
            events,
            reveal,
        });
    }

    fn start_scan(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        let Some(root) = self.source.path() else {
            return;
        };
        self.banner = None;
        if !root.is_dir() {
            let event = LogEvent::NotAFolder(root.display().to_string());
            self.report(Severity::Error, vec![event], None);
            return;
        }
        self.log
            .push(LogEvent::Scanning(root.display().to_string()));
        self.scan_root = self.source.text.trim().to_string();
        self.progress = None;
        // A question about the exams of the earlier scan is void.
        self.overwrite_prompt = None;
        let debug = self.debug_enabled.then_some(self.debug_count);
        self.job = Some(worker::spawn_scan(root, debug, ctx.clone()));
    }

    fn scan_finished(&mut self, result: Result<ScanResult, Cancelled>, debug: Option<DebugDump>) {
        let Ok(result) = result else {
            self.report(Severity::Warning, vec![LogEvent::ScanCancelled], None);
            return;
        };
        let report = &result.report;
        let done = LogEvent::ScanDone {
            files: report.files_scanned,
            studies: report.studies_found,
            skipped: report.skipped_non_xray,
            secs: report.elapsed.as_secs_f64(),
        };
        let dose_reports = (report.dose_reports > 0).then(|| LogEvent::DoseReports {
            files: report.dose_reports,
            added: report.from_reports(self.dap_unit),
            report_only: report.report_only_studies,
        });
        let checks = report.warning_count(self.dap_unit);
        if checks > 0 {
            let warnings = LogEvent::Warnings(Box::new(report.clone()), self.dap_unit);
            self.log.push(warnings);
        }
        let mut events = vec![done];
        if result.records.is_empty() {
            events.push(LogEvent::NoStudies);
        }
        if checks > 0 {
            events.push(LogEvent::ChecksToReview(checks));
        }
        let severity = if events.len() > 1 {
            Severity::Warning
        } else {
            Severity::Success
        };
        // Said last: what was skipped and what the reports added is news, not a
        // problem.
        if !report.skipped_modalities.is_empty() {
            events.push(LogEvent::Skipped(report.skipped_modalities.clone()));
        }
        events.extend(dose_reports);
        self.report(severity, events, None);
        let years = summary::years(&result.records);
        let selected = years.iter().map(|(year, _)| year.clone()).collect();
        let picked = result.records.len();
        let types = summary::exam_types(&result.records);
        let chosen_types = types.iter().map(|(name, _)| name.clone()).collect();
        self.scanned = Some(Scanned {
            root: self.scan_root.clone(),
            result,
            years,
            selected,
            types,
            chosen_types,
            type_search: String::new(),
            range: DateRange::default(),
            picked,
            undated: 0,
        });
        self.summary = None;
        self.tab = if debug.is_some() {
            Tab::Debug
        } else {
            Tab::Summary
        };
        self.debug_dump = debug;
        self.debug_text = None;
    }

    /// The scanned data no longer matches the source field.
    fn stale(&self) -> bool {
        self.scanned
            .as_ref()
            .is_some_and(|s| s.root != self.source.text.trim())
    }

    fn request_export(&mut self, ctx: &Context) {
        let Some(target) = output_path(&self.output) else {
            return;
        };
        let confirmed = self.replace_confirmed.as_ref() == Some(&target);
        self.output.set(target.clone());
        if target.is_file() && !confirmed {
            self.overwrite_prompt = Some(target);
        } else {
            self.start_export(target, ctx);
        }
    }

    fn start_export(&mut self, target: PathBuf, ctx: &Context) {
        if self.busy() {
            return;
        }
        let Some(scanned) = &self.scanned else {
            return;
        };
        let found = &scanned.result.records;
        let mut records = summary::filter_years(found, &scanned.selected);
        let selection = summary::narrow(found, &mut records, scanned.type_filter(), &scanned.range);
        let records: Vec<StudyRecord> = records.into_iter().cloned().collect();
        if records.is_empty() {
            return;
        }
        self.banner = None;
        self.log.push(LogEvent::Exporting(records.len()));
        let report = scanned.result.report.clone();
        self.job = Some(worker::spawn_export(
            records,
            report,
            selection,
            worker::ExportOptions {
                excel: self.excel_lang,
                unit: self.dap_unit,
                values: self.dap_values,
                period: self.group_by,
            },
            target,
            ctx.clone(),
        ));
    }

    fn export_finished(&mut self, outcome: Result<SaveOutcome, ExportError>, rows: usize) {
        self.replace_confirmed = None;
        // Anything but a plain success has to be seen: the window stays open.
        if !matches!(outcome, Ok(SaveOutcome::Saved(_))) {
            self.close_after_export = false;
        }
        let text = |path: &Path| path.display().to_string();
        match outcome {
            Ok(SaveOutcome::Saved(path)) => {
                let event = LogEvent::Saved {
                    path: text(&path),
                    rows,
                };
                self.report(Severity::Success, vec![event], Some(path));
            }
            Ok(SaveOutcome::SavedElsewhere {
                requested,
                actual,
                cause,
            }) => {
                let events = vec![
                    LogEvent::Locked {
                        requested: text(&requested),
                        cause,
                    },
                    LogEvent::SavedAlternate {
                        path: text(&actual),
                        rows,
                    },
                ];
                self.report(Severity::Warning, events, Some(actual));
            }
            Err(error) => {
                let event = match error {
                    ExportError::Save(SaveError::IsDicom(path)) => {
                        LogEvent::DicomTarget(text(&path))
                    }
                    ExportError::Save(SaveError::IsDirectory(path)) => {
                        LogEvent::FolderTarget(text(&path))
                    }
                    ExportError::Save(SaveError::NotAFile(path)) => {
                        LogEvent::SpecialTarget(text(&path))
                    }
                    ExportError::Save(SaveError::Io(e)) => LogEvent::Failed(e.to_string()),
                    ExportError::Build(detail) => LogEvent::Failed(detail),
                };
                self.report(Severity::Error, vec![event], None);
            }
        }
    }

    fn reveal(&mut self, path: &Path) {
        if let Err(e) = platform::reveal_in_file_manager(path) {
            self.report(
                Severity::Error,
                vec![LogEvent::OpenFailed(e.to_string())],
                None,
            );
        }
    }

    fn pick(&mut self, what: Picking, frame: &eframe::Frame, ctx: &Context) {
        let dialog = match what {
            Picking::Source => {
                let mut dialog = rfd::FileDialog::new().set_title(self.ui_lang.pick_source_title());
                if let Some(dir) = self.source.path().filter(|p| p.is_dir()) {
                    dialog = dialog.set_directory(dir);
                }
                dialog
            }
            Picking::Output => {
                let current = output_path(&self.output);
                let name = current
                    .as_deref()
                    .and_then(Path::file_name)
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| DEFAULT_OUTPUT.to_string());
                let folder = current
                    .as_deref()
                    .and_then(Path::parent)
                    .filter(|p| p.is_dir())
                    .map(Path::to_path_buf)
                    .unwrap_or_else(default_folder);
                rfd::FileDialog::new()
                    .set_title(self.ui_lang.pick_output_title())
                    .add_filter("Excel", &["xlsx"])
                    .set_file_name(name)
                    .set_directory(folder)
            }
        };
        self.picker = Some(worker::spawn_picker(
            what,
            dialog.set_parent(frame),
            ctx.clone(),
        ));
    }

    /// Collect results from background threads.
    fn poll(&mut self) {
        if let Some(picker) = &self.picker {
            match picker.rx.try_recv() {
                Ok(picked) => {
                    let what = picker.what;
                    self.picker = None;
                    if let Some(path) = picked {
                        match what {
                            Picking::Source => self.source.set(path),
                            Picking::Output => {
                                self.replace_confirmed = Some(path.clone());
                                self.output.set(path);
                            }
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => self.picker = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        while let Some(job) = &self.job {
            match job.rx.try_recv() {
                Ok(Message::Progress(progress)) => self.progress = Some(progress),
                Ok(Message::Scanned { result, debug }) => {
                    self.job = None;
                    self.scan_finished(result.map(|result| *result), debug);
                }
                Ok(Message::Exported { outcome, rows }) => {
                    self.job = None;
                    self.export_finished(outcome, rows);
                }
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.close_after_export = false;
                    self.report(Severity::Error, vec![LogEvent::WorkerFailed], None);
                }
                Err(TryRecvError::Empty) => break,
            }
        }
    }

    fn set_ui_lang(&mut self, lang: Lang) {
        self.ui_lang = UiLang(lang);
        self.settings.ui_lang = lang;
        self.unsaved_settings = true;
    }

    fn set_excel_lang(&mut self, lang: Lang) {
        self.excel_lang = ExcelLang(lang);
        self.settings.excel_lang = lang;
        self.unsaved_settings = true;
        self.summary = None;
    }

    fn set_group_by(&mut self, period: Period) {
        self.group_by = period;
        self.settings.group_by = period;
        self.unsaved_settings = true;
        self.summary = None;
    }

    // ── Layout ──────────────────────────────────────────────────────

    fn top_bar(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(t.app_title()).heading().strong());
                if ui.available_width() > 660.0 {
                    ui.label(RichText::new(t.app_subtitle()).weak());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t.about_button()).clicked() {
                        self.about_open = true;
                    }
                    let dark = ui.ctx().theme() == Theme::Dark;
                    let label = if dark {
                        t.theme_light()
                    } else {
                        t.theme_dark()
                    };
                    if ui.button(label).on_hover_text(t.theme_hover()).clicked() {
                        self.settings.theme = if dark {
                            ThemeChoice::Light
                        } else {
                            ThemeChoice::Dark
                        };
                        ui.ctx().set_theme(self.settings.theme.preference());
                        self.unsaved_settings = true;
                    }
                    ui.separator();
                    if let Some(lang) =
                        language_selector(ui, t.label_excel_lang(), self.excel_lang.0)
                    {
                        self.set_excel_lang(lang);
                    }
                    ui.separator();
                    if let Some(lang) = language_selector(ui, t.label_ui_lang(), self.ui_lang.0) {
                        self.set_ui_lang(lang);
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    fn source_card(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let t = self.ui_lang;
        let idle = !self.busy();
        card(ui, |ui| {
            ui.label(section_title(t.card_source()));
            ui.add_enabled_ui(idle, |ui| {
                let label = ui.label(t.label_source());
                row_from_right(ui, |ui| {
                    if ui.button(RichText::new(t.scan()).strong()).clicked() {
                        self.start_scan(&ui.ctx().clone());
                    }
                    if ui.button(t.browse()).clicked() {
                        self.pick(Picking::Source, frame, &ui.ctx().clone());
                    }
                    let edit = text_box(
                        ui,
                        TextEdit::singleline(&mut self.source.text)
                            .hint_text(t.hint_source())
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(label.id);
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.start_scan(&ui.ctx().clone());
                    }
                });

                let label = ui.label(t.label_output());
                row_from_right(ui, |ui| {
                    if ui.button(t.open_folder()).clicked()
                        && let Some(target) = output_path(&self.output)
                    {
                        self.reveal(&target);
                    }
                    if ui.button(t.save_as()).clicked() {
                        self.pick(Picking::Output, frame, &ui.ctx().clone());
                    }
                    text_box(
                        ui,
                        TextEdit::singleline(&mut self.output.text).desired_width(f32::INFINITY),
                    )
                    .labelled_by(label.id);
                });
            });
            if self.stale() {
                let (text, _) = theme::palette(ui.ctx().theme()).warning;
                ui.colored_label(text, format!("⚠  {}", t.source_changed()));
            }
        });
    }

    fn years_card(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        let idle = !self.busy();
        card(ui, |ui| {
            ui.add_enabled_ui(idle, |ui| {
                let has_years = self.scanned.as_ref().is_some_and(|s| !s.years.is_empty());
                ui.horizontal(|ui| {
                    ui.label(section_title(t.card_years()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(has_years, |ui| {
                            let none = ui.button(t.select_none()).clicked();
                            let all = ui.button(t.select_all()).clicked();
                            if (all || none)
                                && let Some(s) = &mut self.scanned
                            {
                                s.selected = if all {
                                    s.years.iter().map(|(year, _)| year.clone()).collect()
                                } else {
                                    BTreeSet::new()
                                };
                                s.recount();
                                self.summary = None;
                            }
                        });
                    });
                });
                match &mut self.scanned {
                    Some(s) if !s.years.is_empty() => {
                        let mut changed = false;
                        ui.horizontal_wrapped(|ui| {
                            for (year, count) in &s.years {
                                let mut on = s.selected.contains(year);
                                let label = format!("{year}  ({})", t.studies_count(*count));
                                if ui.checkbox(&mut on, label).changed() {
                                    if on {
                                        s.selected.insert(year.clone());
                                    } else {
                                        s.selected.remove(year);
                                    }
                                    changed = true;
                                }
                            }
                        });
                        if changed {
                            s.recount();
                            self.summary = None;
                        }
                    }
                    Some(_) => {
                        ui.label(RichText::new(t.no_studies()).weak());
                    }
                    None => {
                        ui.label(RichText::new(t.years_empty()).weak());
                    }
                }
                self.types_section(ui);
                let mut period = self.group_by;
                ui.horizontal_wrapped(|ui| {
                    ui.label(t.group_by_label())
                        .on_hover_text(t.group_by_hint());
                    for (choice, text) in [
                        (Period::Day, t.group_day()),
                        (Period::Month, t.group_month()),
                    ] {
                        ui.selectable_value(&mut period, choice, text)
                            .on_hover_text(t.group_by_hint());
                    }
                });
                if period != self.group_by {
                    self.set_group_by(period);
                }
                self.range_row(ui);
                ui.horizontal_wrapped(|ui| {
                    ui.label(t.dap_unit_label())
                        .on_hover_text(t.dap_unit_hint());
                    let dgycm2 = format!("{} (standard)", DapUnit::DGyCm2.symbol());
                    for (choice, text) in [
                        (DapChoice::Auto, t.dap_auto()),
                        (DapChoice::DGyCm2, dgycm2.as_str()),
                        (DapChoice::GyM2, DapUnit::GyM2.symbol()),
                    ] {
                        ui.radio_value(&mut self.dap_unit, choice, text)
                            .on_hover_text(t.dap_unit_hint());
                    }
                });
                self.unit_row(ui);
                self.values_row(ui);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.debug_enabled, t.debug())
                        .on_hover_text(t.debug_hint());
                    ui.add_enabled_ui(self.debug_enabled, |ui| {
                        let label = ui.label(t.debug_count());
                        ui.add(DragValue::new(&mut self.debug_count).range(1..=500))
                            .labelled_by(label.id);
                    });
                    if let Some(s) = self.scanned.as_ref().filter(|s| !s.years.is_empty()) {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let total = s.result.records.len();
                            ui.label(t.selection_count(s.selected_count(), total));
                        });
                    }
                });
            });
        });
    }

    /// Which exam types go into the workbook.
    fn types_section(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        let excel = self.excel_lang;
        let Some(scanned) = self.scanned.as_mut().filter(|s| !s.types.is_empty()) else {
            return;
        };
        let title = t.types_title(scanned.chosen_types.len(), scanned.types.len());
        let mut title = RichText::new(title);
        if scanned.type_filter().is_some() {
            title = title.color(theme::palette(ui.ctx().theme()).warning.0);
        }
        let before = scanned.chosen_types.clone();
        CollapsingHeader::new(title)
            .id_salt("exam_types")
            .show(ui, |ui| {
                // Named as the workbook names them, each with the name the
                // scan uses where two would otherwise look the same.
                let written = |name: &str| match name {
                    "" => t.no_type().to_string(),
                    name => exam_type_for(name, excel),
                };
                let mut same: BTreeMap<String, usize> = BTreeMap::new();
                for (name, _) in &scanned.types {
                    *same.entry(written(name)).or_default() += 1;
                }
                let needle = scanned.type_search.trim().to_uppercase();
                let mut shown: Vec<(String, &String, usize)> = scanned
                    .types
                    .iter()
                    .map(|(name, count)| {
                        let mut label = written(name);
                        if same[&label] > 1 {
                            label = format!("{label} [{name}]");
                        }
                        (label, name, *count)
                    })
                    // The search also takes the Italian name.
                    .filter(|(label, name, _)| {
                        label.to_uppercase().contains(&needle) || name.contains(&needle)
                    })
                    .collect();
                shown.sort();
                ui.horizontal_wrapped(|ui| {
                    text_box(
                        ui,
                        TextEdit::singleline(&mut scanned.type_search)
                            .hint_text(t.types_search())
                            .desired_width(200.0),
                    );
                    if ui.button(t.types_all()).clicked() {
                        scanned.chosen_types =
                            scanned.types.iter().map(|(n, _)| n.clone()).collect();
                    }
                    if ui.button(t.types_none()).clicked() {
                        scanned.chosen_types.clear();
                    }
                    if !needle.is_empty()
                        && !shown.is_empty()
                        && ui.button(t.types_only_found(shown.len())).clicked()
                    {
                        scanned.chosen_types = shown.iter().map(|(_, n, _)| (*n).clone()).collect();
                    }
                });
                if shown.is_empty() {
                    ui.label(RichText::new(t.types_no_match()).weak());
                }
                ScrollArea::vertical()
                    .id_salt("exam_type_list")
                    .max_height(180.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (label, name, count) in &shown {
                                let mut on = scanned.chosen_types.contains(*name);
                                let label = format!("{label}  ({count})");
                                if ui.checkbox(&mut on, label).changed() {
                                    if on {
                                        scanned.chosen_types.insert((*name).clone());
                                    } else {
                                        scanned.chosen_types.remove(*name);
                                    }
                                }
                            }
                        });
                    });
            });
        if scanned.chosen_types != before {
            scanned.recount();
            self.summary = None;
        }
    }

    /// From / To, in months or days like the summary.
    fn range_row(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        let period = self.group_by;
        let Some(scanned) = self.scanned.as_mut().filter(|s| !s.years.is_empty()) else {
            return;
        };
        let mut range = scanned.range.clone();
        ui.horizontal_wrapped(|ui| {
            let choices = |records: &[StudyRecord], selected: &BTreeSet<String>| -> Vec<String> {
                let records = summary::filter_years(records, selected);
                summary::period_choices(&records, period)
            };
            for (id, label, value) in [
                ("range_from", t.range_from(), &mut range.from),
                ("range_to", t.range_to(), &mut range.to),
            ] {
                let label = ui.label(label).on_hover_text(t.range_hint());
                date_bound(ui, id, label.id, value, t.range_any(), || {
                    choices(&scanned.result.records, &scanned.selected)
                });
            }
        });
        if range != scanned.range {
            scanned.range = range;
            scanned.recount();
            self.summary = None;
        }
        let (color, _) = theme::palette(ui.ctx().theme()).warning;
        if scanned.range.is_reversed() {
            ui.label(RichText::new(t.range_reversed()).color(color));
        }
        if scanned.undated > 0 {
            let line = format!("⚠  {}", t.undated_left_out(scanned.undated));
            ui.add(Label::new(RichText::new(line).color(color)).wrap());
        }
    }

    /// Said next to the unit choice: what automatic mode decided, or that the
    /// dose reports contradict a forced unit.
    fn unit_row(&mut self, ui: &mut Ui) {
        let Some(scanned) = &self.scanned else {
            return;
        };
        let report = &scanned.result.report;
        let Some(unit) = self.dap_unit.fixed() else {
            if report.studies_found > 0 {
                let line = self.ui_lang.window_auto_units(&report.auto_units);
                ui.add(Label::new(RichText::new(line).weak()).wrap());
            }
            return;
        };
        if report.unit_doubt(unit) == 0 {
            return;
        }
        let (color, _) = theme::palette(ui.ctx().theme()).warning;
        let line = format!("⚠  {}", report.unit_doubt_warning(self.ui_lang, unit));
        ui.add(Label::new(RichText::new(line).color(color)).wrap());
    }

    /// How many of each exam's DAP values to export, and what that leaves out.
    fn values_row(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        let mut all = self.dap_values == DapValues::All;
        ui.horizontal_wrapped(|ui| {
            let label = ui
                .label(t.dap_values_label())
                .on_hover_text(t.dap_values_hint());
            ui.checkbox(&mut all, t.dap_values_all())
                .on_hover_text(t.dap_values_hint());
            ui.add_enabled(!all, DragValue::new(&mut self.dap_first).range(1..=999))
                .labelled_by(label.id)
                .on_hover_text(t.dap_values_hint());
        });
        self.dap_values = if all {
            DapValues::All
        } else {
            DapValues::First(self.dap_first)
        };
        let Some(limit) = self.dap_values.limit() else {
            return;
        };
        let cut = self.scanned.as_ref().map_or(0, |scanned| {
            let records = scanned.records();
            let values = self.dap_values;
            let choice = self.dap_unit;
            records
                .iter()
                .filter(|r| {
                    let daps = r.daps_for(choice).len();
                    values.shown(daps) < daps
                })
                .count()
        });
        if cut > 0 {
            let (color, _) = theme::palette(ui.ctx().theme()).warning;
            let line = format!("⚠  {}", t.warn_more_values(cut, limit));
            ui.add(Label::new(RichText::new(line).color(color)).wrap());
        }
    }

    fn export_row(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        let blocker = match &self.scanned {
            None => Some(t.scan_first_hint()),
            Some(_) if self.stale() => Some(t.source_changed()),
            Some(s) if s.selected.is_empty() => Some(t.select_year_hint()),
            Some(s) if s.selected_count() == 0 => Some(s.why_empty(t)),
            Some(_) => None,
        };
        let enabled = blocker.is_none() && !self.busy() && !self.output.text.trim().is_empty();
        let palette = theme::palette(ui.ctx().theme());
        ui.horizontal(|ui| {
            let text = RichText::new(t.export_excel())
                .size(16.0)
                .strong()
                .color(palette.on_accent);
            let button = Button::new(text)
                .fill(palette.accent)
                .min_size([220.0, 40.0].into());
            let mut response = ui.add_enabled(enabled, button);
            if let Some(hint) = blocker {
                response = response.on_disabled_hover_text(hint);
                ui.label(RichText::new(hint).weak());
            }
            if response.clicked() {
                self.request_export(&ui.ctx().clone());
            }
        });
    }

    /// Progress of the running job, or the outcome of the last action.
    fn status(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        if let Some(job) = &self.job {
            card(ui, |ui| match (job.kind, self.progress) {
                (JobKind::Scan, progress) => {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(t.cancel()).clicked() {
                                job.cancel.store(true, Ordering::Relaxed);
                            }
                            match progress.filter(|p| p.total > 0) {
                                Some(p) => {
                                    let text = t.progress(p.done, p.total, p.studies, p.skipped);
                                    ui.add(
                                        ProgressBar::new(p.done as f32 / p.total as f32).text(text),
                                    );
                                }
                                None => {
                                    ui.label(t.scanning());
                                    ui.spinner();
                                }
                            }
                        });
                    });
                }
                (JobKind::Export, _) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if self.close_after_export {
                            t.closing_after_export()
                        } else {
                            t.exporting()
                        });
                    });
                }
            });
            return;
        }

        let Some(banner) = &self.banner else {
            return;
        };
        let palette = theme::palette(ui.ctx().theme());
        let ((text, fill), icon) = match banner.severity {
            Severity::Success => (palette.success, "✔"),
            Severity::Warning => (palette.warning, "⚠"),
            Severity::Error => (palette.error, "✖"),
        };
        let mut dismiss = false;
        let mut reveal = None;
        Frame::new()
            .fill(fill)
            .corner_radius(8)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (index, event) in banner.events.iter().enumerate() {
                    let prefix = if index == 0 { icon } else { "    " };
                    let line = format!("{prefix}  {}", event.text(t));
                    ui.add(Label::new(RichText::new(line).color(text)).wrap());
                }
                ui.horizontal(|ui| {
                    if banner.reveal.is_some() && ui.button(t.open_folder()).clicked() {
                        reveal.clone_from(&banner.reveal);
                    }
                    if ui.button(t.dismiss()).clicked() {
                        dismiss = true;
                    }
                });
            });
        if dismiss {
            self.banner = None;
        }
        if let Some(path) = reveal {
            self.reveal(&path);
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        ui.horizontal(|ui| {
            for (tab, label) in [
                (Tab::Summary, t.tab_summary()),
                (Tab::Logs, t.tab_logs()),
                (Tab::Debug, t.tab_debug()),
            ] {
                ui.selectable_value(&mut self.tab, tab, RichText::new(label).strong());
            }
        });
        card(ui, |ui| match self.tab {
            Tab::Summary => self.summary_tab(ui),
            Tab::Logs => self.logs_tab(ui),
            Tab::Debug => self.debug_tab(ui),
        });
    }

    fn summary_tab(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        let Some(scanned) = &self.scanned else {
            ui.label(RichText::new(t.summary_empty()).weak());
            return;
        };
        let excel = self.excel_lang;
        let period = self.group_by;
        let view = self.summary.get_or_insert_with(|| {
            let records = scanned.records();
            let table = summary::summary_table(&records, excel, period);
            let images = table
                .as_ref()
                .map(|table| summary::image_table(table, &records, excel, period));
            SummaryView {
                studies: records.len(),
                table,
                images,
                ages: summary::age_counts(&records),
            }
        });

        let warnings = scanned.result.report.warnings(t, self.dap_unit);
        if !warnings.is_empty() {
            ui.label(section_title(t.data_quality()));
            let (color, _) = theme::palette(ui.ctx().theme()).warning;
            for warning in warnings {
                let line = if warning.starts_with(' ') {
                    warning
                } else {
                    format!("⚠  {warning}")
                };
                ui.add(Label::new(RichText::new(line).color(color)).wrap());
            }
            ui.add_space(6.0);
        }

        if view.studies == 0 {
            ui.label(RichText::new(scanned.why_empty(t)).weak());
        } else {
            if let Some(table) = &view.table {
                ui.label(section_title(match period {
                    Period::Month => t.by_month(),
                    Period::Day => t.by_day(),
                }));
                table::show(ui, t, table, period, "exams");
                ui.add_space(6.0);
            }
            if let Some(images) = &view.images {
                ui.label(section_title(match period {
                    Period::Month => t.images_by_month(),
                    Period::Day => t.images_by_day(),
                }));
                table::show(ui, t, images, period, "images");
                ui.add_space(6.0);
            }
            ui.label(section_title(t.by_age()));
            Grid::new("summary_ages")
                .striped(true)
                .min_row_height(22.0)
                .show(ui, |ui| {
                    for (label, count) in AGE_LABELS.iter().zip(view.ages.groups) {
                        ui.monospace(*label);
                        ui.monospace(format!("{count:>6}"));
                        ui.end_row();
                    }
                    if view.ages.unknown > 0 {
                        ui.label(t.unknown_age());
                        ui.monospace(format!("{:>6}", view.ages.unknown));
                        ui.end_row();
                    }
                });
        }
    }

    fn logs_tab(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        let text = self.log_text();
        ui.horizontal(|ui| {
            if ui.button(t.copy()).clicked() {
                ui.ctx().copy_text(text.clone());
            }
            if ui.button(t.clear()).clicked() {
                self.log.clear();
            }
        });
        read_only_text(ui, "log_text", &text);
    }

    fn debug_tab(&mut self, ui: &mut Ui) {
        let t = self.ui_lang;
        let (color, _) = theme::palette(ui.ctx().theme()).warning;
        ui.add(Label::new(RichText::new(format!("⚠  {}", t.debug_privacy())).color(color)).wrap());
        let Some(dump) = &self.debug_dump else {
            ui.label(RichText::new(t.debug_empty()).weak());
            return;
        };
        let unit = self.dap_unit;
        if self
            .debug_text
            .as_ref()
            .is_none_or(|(lang, shown, _)| *lang != t.0 || *shown != unit)
        {
            self.debug_text = Some((t.0, unit, dump.render(t, unit)));
        }
        if let Some((_, _, text)) = &self.debug_text {
            if ui.button(t.copy()).clicked() {
                ui.ctx().copy_text(text.clone());
            }
            read_only_text(ui, "debug_text", text);
        }
    }

    fn modals(&mut self, ctx: &Context) {
        if self.about_open && about::show(ctx, self.ui_lang) {
            self.about_open = false;
        }
        let Some(path) = self.overwrite_prompt.clone() else {
            return;
        };
        let t = self.ui_lang;
        let mut decision = None;
        let response = Modal::new(Id::unique("overwrite")).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.label(section_title(t.overwrite_question()));
            ui.label(path.display().to_string());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(t.overwrite()).clicked() {
                    decision = Some(true);
                }
                if ui.button(t.cancel()).clicked() {
                    decision = Some(false);
                }
            });
        });
        if response.should_close() {
            decision.get_or_insert(false);
        }
        if let Some(replace) = decision {
            self.overwrite_prompt = None;
            if replace {
                self.start_export(path, ctx);
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // Closing now would leave the workbook unwritten, without a word. Asked
        // before `poll`, so that an export which has just ended is judged too.
        if ctx.input(|i| i.viewport().close_requested())
            && self
                .job
                .as_ref()
                .is_some_and(|job| job.kind == JobKind::Export)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_after_export = true;
        }
        self.poll();
        if self.close_after_export && self.job.is_none() {
            self.close_after_export = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        match self.frames_left {
            Some(0) if !self.busy() => {
                let _ = writeln!(std::io::stdout(), "smoke test: window drawn");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                self.frames_left = None;
            }
            Some(left) => {
                self.frames_left = Some(left.saturating_sub(1));
                ctx.request_repaint();
            }
            None => {}
        }
        // A folder dragged onto the window.
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path())
                .find(|p| p.is_dir())
                .map(Path::to_path_buf)
        });
        // While the question whether to overwrite is open, the exams it is about
        // must stay: a folder dropped then is ignored.
        if let Some(folder) = dropped
            && !self.busy()
            && self.overwrite_prompt.is_none()
        {
            self.source.set(folder);
            self.start_scan(ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.top_bar(ui);
        egui::CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().scroll = ScrollStyle::solid();
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.source_card(ui, frame);
                self.years_card(ui);
                self.export_row(ui);
                self.status(ui);
                ui.add_space(4.0);
                self.tabs(ui);
            });
        });
        self.modals(&ui.ctx().clone());

        // eframe only auto-saves while it is painting, so an idle window would
        // keep a new theme or language in memory until it is closed.
        if self.unsaved_settings
            && let Some(storage) = frame.storage_mut()
        {
            eframe::set_value(storage, eframe::APP_KEY, &self.settings);
            storage.flush();
            self.unsaved_settings = false;
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
    }

    /// egui's own memory would keep the contents of text fields (paths).
    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn card(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    theme::card(ui.ctx().theme()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        contents(ui);
    });
    ui.add_space(2.0);
}

/// A single line filled from the right, so a text field can take what is left.
fn row_from_right(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), contents);
}

fn section_title(text: &str) -> RichText {
    RichText::new(text).strong().size(15.5)
}

/// A text box. egui outlines the focused one in the colour it writes selected
/// text in, which here is white: on a light card the box would lose its outline
/// while being typed in.
fn text_box(ui: &mut Ui, edit: TextEdit<'_>) -> egui::Response {
    ui.scope(|ui| {
        if ui.ctx().theme() == Theme::Light {
            let accent = theme::palette(Theme::Light).accent;
            let selection = &mut ui.visuals_mut().selection;
            selection.stroke.color = accent;
            selection.bg_fill = accent.gamma_multiply(0.25);
        }
        ui.add(edit)
    })
    .inner
}

/// A From or To choice: any date, or one of the months or days that have
/// studies. Only the rows in view are built: years of days make a long list.
fn date_bound(
    ui: &mut Ui,
    id: &str,
    label: Id,
    value: &mut Option<String>,
    any: &str,
    choices: impl FnOnce() -> Vec<String>,
) {
    let shown = value
        .as_deref()
        .map_or_else(|| any.to_string(), summary::bound_label);
    ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(120.0)
        // The list below scrolls itself.
        .height(f32::INFINITY)
        .show_ui(ui, |ui| {
            if ui.selectable_label(value.is_none(), any).clicked() {
                *value = None;
            }
            let choices = choices();
            let row = ui.spacing().interact_size.y;
            ScrollArea::vertical().max_height(240.0).show_rows(
                ui,
                row,
                choices.len(),
                |ui, rows| {
                    for choice in &choices[rows] {
                        let chosen = value.as_ref() == Some(choice);
                        let text = summary::bound_label(choice);
                        if ui.selectable_label(chosen, text).clicked() {
                            *value = Some(choice.clone());
                        }
                    }
                },
            );
        })
        .response
        .labelled_by(label);
}

/// `label  IT EN`, laid out right to left; returns a newly picked language.
fn language_selector(ui: &mut Ui, label: &str, current: Lang) -> Option<Lang> {
    let mut picked = None;
    for (lang, text) in [(Lang::En, "EN"), (Lang::It, "IT")] {
        if ui.selectable_label(current == lang, text).clicked() && current != lang {
            picked = Some(lang);
        }
    }
    ui.label(label);
    picked
}

/// Selectable, scrollable, not editable.
fn read_only_text(ui: &mut Ui, id: &str, mut text: &str) {
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(320.0)
        // Full height even when it starts near the bottom of the window.
        .min_scrolled_height(320.0)
        .show(ui, |ui| {
            text_box(
                ui,
                TextEdit::multiline(&mut text)
                    .font(TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
        });
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::{Sender, channel};

    use eframe::egui::{ViewportCommand, ViewportEvent, ViewportId};
    use egui_kittest::Harness;

    use super::super::worker::Message;
    use super::*;

    type Window = Harness<'static, App>;

    fn window() -> Window {
        Harness::builder().build_eframe(|cc| App::new(cc, GuiOverrides::default()))
    }

    /// A window in which an export is running, and the end of its channel.
    fn exporting() -> (Window, Sender<Message>) {
        let mut window = window();
        let (tx, rx) = channel();
        window.state_mut().job = Some(Job {
            kind: JobKind::Export,
            cancel: Arc::new(AtomicBool::new(false)),
            rx,
        });
        (window, tx)
    }

    /// One frame, after the title bar's close button if `close`: what the
    /// window then asks of the system.
    fn frame(window: &mut Window, close: bool) -> Vec<ViewportCommand> {
        if close {
            let viewport = window.input_mut().viewports.get_mut(&ViewportId::ROOT);
            viewport
                .expect("the window")
                .events
                .push(ViewportEvent::Close);
        }
        window.step();
        window.output().viewport_output[&ViewportId::ROOT]
            .commands
            .clone()
    }

    #[test]
    fn closing_waits_until_the_workbook_is_saved() {
        let (mut window, tx) = exporting();
        assert!(frame(&mut window, true).contains(&ViewportCommand::CancelClose));
        assert!(!frame(&mut window, false).contains(&ViewportCommand::Close));
        let outcome = Ok(SaveOutcome::Saved("exams.xlsx".into()));
        tx.send(Message::Exported { outcome, rows: 1 }).unwrap();
        assert!(frame(&mut window, false).contains(&ViewportCommand::Close));
    }

    #[test]
    fn the_window_stays_open_if_the_workbook_is_elsewhere_or_missing() {
        let elsewhere = Ok(SaveOutcome::SavedElsewhere {
            requested: "exams.xlsx".into(),
            actual: "exams_1.xlsx".into(),
            cause: "locked".into(),
        });
        let failed = Err(ExportError::Build("disk full".into()));
        // The last one: the worker is gone without a word.
        for outcome in [Some(elsewhere), Some(failed), None] {
            let (mut window, tx) = exporting();
            assert!(frame(&mut window, true).contains(&ViewportCommand::CancelClose));
            match outcome {
                Some(outcome) => tx.send(Message::Exported { outcome, rows: 1 }).unwrap(),
                None => drop(tx),
            }
            assert!(!frame(&mut window, false).contains(&ViewportCommand::Close));
            assert!(!window.state().close_after_export);
        }
    }

    #[test]
    fn closing_at_other_times_is_not_held_back() {
        let mut window = window();
        assert!(!frame(&mut window, true).contains(&ViewportCommand::CancelClose));
    }

    #[derive(Default)]
    struct Memory(HashMap<String, String>);

    impl eframe::Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_string(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn the_period_is_remembered_and_older_settings_still_load() {
        let mut storage = Memory::default();
        let chosen = Settings {
            group_by: Period::Day,
            ..Settings::default()
        };
        eframe::set_value(&mut storage, eframe::APP_KEY, &chosen);
        let back: Settings = eframe::get_value(&storage, eframe::APP_KEY).unwrap();
        assert_eq!(back.group_by, Period::Day);

        // As written by 0.1.0-rc.2, which had no summary period and remembered
        // a DAP unit that must no longer be applied.
        let rc2 = "(ui_lang:en,excel_lang:en,dap_unit:gym2,theme:System)";
        eframe::Storage::set_string(&mut storage, eframe::APP_KEY, rc2.to_string());
        let old: Settings = eframe::get_value(&storage, eframe::APP_KEY).unwrap();
        assert_eq!(old.group_by, Period::Month);
        assert_eq!(
            (old.ui_lang, old.excel_lang),
            (Lang::En, Lang::En),
            "nothing else was reset"
        );
    }
}
