//! Command line interface, compatible with the original script's flags.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use clap::{ArgAction, CommandFactory, FromArgMatches, Parser};

use crate::debug_dump::debug_dump;
use crate::domain::{AGE_LABELS, DapChoice, DapValues, exam_type_for, printable};
use crate::excel::{SaveError, SaveOutcome, build_workbook, save_workbook};
use crate::i18n::{ExcelLang, Lang, UiLang};
use crate::licenses;
use crate::platform;
use crate::scan::{AutoUnits, StudyRecord, scan};
use crate::summary::{
    DateRange, Period, Selection, SummaryTable, age_counts, bound_label, exam_types, filter_years,
    image_table, narrow, parse_bound, summary_table, years,
};

// `println!` panics once the reader has gone away (`… | head`), which would
// stop an export half way through. These ignore that instead.
macro_rules! say {
    ($($arg:tt)*) => {{
        let _ = writeln!(io::stdout(), $($arg)*);
    }};
}

macro_rules! complain {
    ($($arg:tt)*) => {{
        let _ = writeln!(io::stderr(), $($arg)*);
    }};
}

pub const DEFAULT_OUTPUT: &str = "Archivio_Esami_RX.xlsx";

/// The exit code when the workbook is there, but under another name, because
/// the file asked for was locked. Otherwise: 0 written, 1 not written, 2 wrong
/// arguments.
const SAVED_UNDER_ANOTHER_NAME: u8 = 3;
const PROGRESS_EVERY: u64 = 200;

#[derive(Debug, Parser)]
#[command(
    name = "dicom_to_excel",
    version,
    disable_help_flag = true,
    disable_version_flag = true
)]
pub struct Cli {
    pub folder: Option<PathBuf>,

    #[arg(short, long, value_name = "FILE", default_value = DEFAULT_OUTPUT)]
    pub output: PathBuf,

    #[arg(short, long, value_name = "YYYY[,YYYY]")]
    pub year: Option<String>,

    #[arg(long, value_name = "NAME")]
    pub exam: Vec<String>,

    #[arg(long)]
    pub debug: bool,

    #[arg(
        long,
        value_name = "N",
        default_value_t = 10,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub debug_count: u32,

    #[arg(long, value_name = "it|en", value_enum, ignore_case = true)]
    pub ui_lang: Option<Lang>,

    #[arg(long, value_name = "it|en", value_enum, ignore_case = true)]
    pub excel_lang: Option<Lang>,

    #[arg(long, value_name = "auto|dgycm2|gym2", value_enum, ignore_case = true)]
    pub dap_unit: Option<DapChoice>,

    #[arg(long, value_name = "N|all", value_parser = <DapValues as std::str::FromStr>::from_str)]
    pub dap_values: Option<DapValues>,

    #[arg(long, value_name = "day|month", value_enum, ignore_case = true)]
    pub group_by: Option<Period>,

    #[arg(long, value_name = "DATE")]
    pub from: Option<String>,

    #[arg(long, value_name = "DATE")]
    pub to: Option<String>,

    #[arg(long)]
    pub gui: bool,

    #[arg(long)]
    pub licenses: bool,

    #[arg(short, long, action = ArgAction::Help)]
    help: Option<bool>,

    #[arg(short = 'V', long, action = ArgAction::Version)]
    version: Option<bool>,
}

/// Values the graphical interface takes from the command line.
#[derive(Debug, Default, Clone)]
pub struct GuiOverrides {
    pub ui_lang: Option<Lang>,
    pub excel_lang: Option<Lang>,
    pub dap_unit: Option<DapChoice>,
    pub dap_values: Option<DapValues>,
    pub group_by: Option<Period>,
    pub folder: Option<PathBuf>,
}

#[derive(Debug)]
pub enum Launch {
    Gui(GuiOverrides),
    Cli(Box<Cli>),
    /// Help, version, licences or a usage error was already printed.
    Exit(u8),
}

/// The interface language has to be known before clap builds the help text.
pub fn ui_lang_from_args(args: &[OsString]) -> UiLang {
    let mut found = Lang::default();
    let mut iter = args.iter().map(|a| a.to_string_lossy());
    while let Some(arg) = iter.next() {
        if arg == "--" {
            break;
        }
        let value = if arg == "--ui-lang" {
            iter.next().map(|v| v.into_owned())
        } else {
            arg.strip_prefix("--ui-lang=").map(str::to_string)
        };
        if let Some(lang) = value.as_deref().and_then(Lang::parse) {
            found = lang;
        }
    }
    UiLang(found)
}

/// The clap command with all help text in the interface language.
pub fn command(ui: UiLang) -> clap::Command {
    let template = format!(
        "{{about}}\n\n{usage}: {{usage}}\n\n{arguments}:\n{{positionals}}\n\n{options}:\n{{options}}{{after-help}}",
        usage = ui.cli_usage_heading(),
        arguments = ui.cli_arguments_heading(),
        options = ui.cli_options_heading(),
    );
    Cli::command()
        .about(ui.cli_about())
        .after_help(ui.cli_footer())
        .help_template(template)
        .mut_arg("folder", |a| a.help(ui.cli_help_folder()))
        .mut_arg("output", |a| a.help(ui.cli_help_output()))
        .mut_arg("year", |a| a.help(ui.cli_help_year()))
        .mut_arg("exam", |a| a.help(ui.cli_help_exam()))
        .mut_arg("debug", |a| a.help(ui.cli_help_debug()))
        .mut_arg("debug_count", |a| a.help(ui.cli_help_debug_count()))
        .mut_arg("ui_lang", |a| {
            a.help(ui.cli_help_ui_lang()).hide_possible_values(true)
        })
        .mut_arg("excel_lang", |a| {
            a.help(ui.cli_help_excel_lang()).hide_possible_values(true)
        })
        .mut_arg("dap_unit", |a| {
            a.help(ui.cli_help_dap_unit()).hide_possible_values(true)
        })
        .mut_arg("dap_values", |a| a.help(ui.cli_help_dap_values()))
        .mut_arg("group_by", |a| {
            a.help(ui.cli_help_group_by()).hide_possible_values(true)
        })
        .mut_arg("from", |a| a.help(ui.cli_help_from()))
        .mut_arg("to", |a| a.help(ui.cli_help_to()))
        .mut_arg("gui", |a| a.help(ui.cli_help_gui()))
        .mut_arg("licenses", |a| a.help(ui.cli_help_licenses()))
        .mut_arg("help", |a| a.help(ui.cli_help_help()))
        .mut_arg("version", |a| a.help(ui.cli_help_version()))
}

/// Decide between the graphical and command line interfaces.
pub fn parse(args: Vec<OsString>) -> Launch {
    // Old macOS versions pass a process serial number to launched apps.
    let args: Vec<OsString> = args
        .into_iter()
        .enumerate()
        .filter(|(i, a)| *i == 0 || !a.to_string_lossy().starts_with("-psn_"))
        .map(|(_, a)| a)
        .collect();

    if args.len() <= 1 {
        return Launch::Gui(GuiOverrides::default());
    }
    // A folder dropped onto the program icon (Windows).
    if args.len() == 2 && platform::console_is_ours() && Path::new(&args[1]).is_dir() {
        return Launch::Gui(GuiOverrides {
            folder: Some(PathBuf::from(&args[1])),
            ..GuiOverrides::default()
        });
    }

    let ui = ui_lang_from_args(&args[1..]);
    let parsed = command(ui)
        .try_get_matches_from(args)
        .and_then(|matches| Cli::from_arg_matches(&matches));
    match parsed {
        Ok(cli) if cli.licenses => {
            say!("{}\n{}", licenses::PROJECT, licenses::THIRD_PARTY);
            Launch::Exit(0)
        }
        Ok(cli) if cli.gui => Launch::Gui(GuiOverrides {
            ui_lang: cli.ui_lang,
            excel_lang: cli.excel_lang,
            dap_unit: cli.dap_unit,
            dap_values: cli.dap_values,
            group_by: cli.group_by,
            folder: cli.folder,
        }),
        Ok(cli) => Launch::Cli(Box::new(cli)),
        Err(error) => {
            let _ = error.print();
            Launch::Exit(error.exit_code() as u8)
        }
    }
}

fn print_warnings(warnings: &[String]) {
    for warning in warnings {
        if warning.starts_with(' ') {
            complain!("{warning}");
        } else {
            complain!("⚠️  {warning}");
        }
    }
}

/// Ask which years to export; `None` if the input was closed.
fn prompt_years(
    ui: UiLang,
    available: &[(String, usize)],
    input: &mut dyn BufRead,
) -> io::Result<Option<BTreeSet<String>>> {
    say!("\n📅  {}", ui.cli_years_found());
    for (index, (year, count)) in available.iter().enumerate() {
        say!("  [{}] {year}  ({})", index + 1, ui.studies_count(*count));
    }
    let names: Vec<&str> = available.iter().map(|(y, _)| y.as_str()).collect();
    let example_one = names[names.len() - 1];
    let example_many = names[..2].join(",");
    loop {
        let prompt = ui.cli_year_prompt(example_one, &example_many);
        let _ = write!(io::stdout(), "\n{prompt}");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            say!();
            return Ok(None);
        }
        let tokens: Vec<&str> = line
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            return Ok(Some(names.iter().map(|n| n.to_string()).collect()));
        }
        let invalid: Vec<&str> = tokens
            .iter()
            .copied()
            .filter(|t| !names.contains(t))
            .collect();
        if invalid.is_empty() {
            return Ok(Some(tokens.iter().map(|t| t.to_string()).collect()));
        }
        say!(
            "  ⚠️  {}",
            ui.cli_years_not_found(&printable(&invalid.join(", ")), &names.join(", "))
        );
    }
}

/// `--from` and `--to`, or the value that is not a date.
fn date_range<'a>(from: Option<&'a str>, to: Option<&'a str>) -> Result<DateRange, &'a str> {
    let bound = |text: Option<&'a str>| text.map(|text| parse_bound(text).ok_or(text)).transpose();
    Ok(DateRange {
        from: bound(from)?,
        to: bound(to)?,
    })
}

/// Say what `--from` and `--to` left.
fn report_date_range(ui: UiLang, kept: usize, selection: &Selection) {
    let range = &selection.range;
    if range.is_open() {
        return;
    }
    let end = |bound: &Option<String>| bound.as_deref().map_or("…".into(), bound_label);
    say!(
        "  → {}",
        ui.cli_in_range(kept, &end(&range.from), &end(&range.to))
    );
    if selection.undated > 0 {
        say!("⚠️  {}", ui.undated_left_out(selection.undated));
    }
}

/// What `--year`, or the question about the years, leaves.
enum Years<'a> {
    Chosen(Vec<&'a StudyRecord>),
    /// The input was closed before an answer came.
    Closed,
    /// None of the years asked for is there.
    NoneThere,
}

/// Apply `--year`, or ask when several years are present and no dates were
/// given (a date range already says what is wanted).
fn choose_records<'a>(
    ui: UiLang,
    records: &'a [StudyRecord],
    requested: Option<&str>,
    ranged: bool,
) -> io::Result<Years<'a>> {
    // A year is text from a file, and the terminal obeys control codes in it.
    let available: Vec<(String, usize)> = years(records)
        .into_iter()
        .map(|(year, count)| (printable(&year), count))
        .collect();
    let all = || -> Vec<&StudyRecord> { records.iter().collect() };

    if let Some(requested) = requested {
        let names: Vec<&str> = available.iter().map(|(y, _)| y.as_str()).collect();
        let tokens: Vec<&str> = requested
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        let (valid, invalid): (Vec<&str>, Vec<&str>) =
            tokens.into_iter().partition(|t| names.contains(t));
        if !invalid.is_empty() {
            complain!(
                "⚠️  {}",
                ui.cli_years_not_found(&printable(&invalid.join(", ")), &names.join(", "))
            );
        }
        if valid.is_empty() {
            complain!("❌  {}", ui.cli_no_matching_years());
            return Ok(Years::NoneThere);
        }
        let selected = valid.iter().map(|t| t.to_string()).collect();
        let filtered = filter_years(records, &selected);
        say!(
            "  → {}",
            ui.cli_selected_years(filtered.len(), &valid.join(", "))
        );
        return Ok(Years::Chosen(filtered));
    }

    if available.len() <= 1 || ranged {
        return Ok(Years::Chosen(all()));
    }
    if !io::stdin().is_terminal() {
        say!("  → {}", ui.cli_non_interactive());
        return Ok(Years::Chosen(all()));
    }
    let Some(selected) = prompt_years(ui, &available, &mut io::stdin().lock())? else {
        return Ok(Years::Closed);
    };
    let filtered = filter_years(records, &selected);
    if selected.len() == available.len() {
        say!("  → {}", ui.cli_exporting_all(filtered.len()));
    } else {
        let names: Vec<&str> = selected.iter().map(String::as_str).collect();
        say!(
            "  → {}",
            ui.cli_selected_years(filtered.len(), &names.join(", "))
        );
    }
    Ok(Years::Chosen(filtered))
}

/// The exam types `--exam` asks for, named as the scan names them, or `None`
/// for all. A name may be written as a workbook of either language writes it,
/// in any case. `Err` holds the names that match nothing.
fn chosen_types(
    records: &[StudyRecord],
    wanted: &[String],
) -> Result<Option<BTreeSet<String>>, Vec<String>> {
    if wanted.is_empty() {
        return Ok(None);
    }
    let found = exam_types(records);
    let mut chosen = BTreeSet::new();
    let mut unknown = Vec::new();
    for wanted in wanted {
        let asked = wanted.trim().to_uppercase();
        let mut matched = false;
        for (name, _) in found.iter().filter(|(name, _)| !name.is_empty()) {
            let written = |lang| exam_type_for(name, ExcelLang(lang)).to_uppercase();
            if [Lang::It, Lang::En]
                .into_iter()
                .any(|l| written(l) == asked)
            {
                chosen.insert(name.clone());
                matched = true;
            }
        }
        if !matched {
            unknown.push(wanted.clone());
        }
    }
    if unknown.is_empty() {
        Ok(Some(chosen))
    } else {
        Err(unknown)
    }
}

/// Exam type names with their counts, as a workbook in `lang` writes them.
fn named_types(records: &[StudyRecord], lang: ExcelLang) -> String {
    let names: Vec<String> = exam_types(records)
        .into_iter()
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, count)| format!("{} ({count})", printable(&exam_type_for(&name, lang))))
        .collect();
    names.join(", ")
}

/// Exam types down, months across.
fn print_months(ui: UiLang, title: &str, table: &SummaryTable) {
    let total_label = ui.col_total();
    let type_width = table
        .rows
        .iter()
        .map(|r| r.exam_type.chars().count())
        .chain([total_label.chars().count()])
        .max()
        // Rust cannot pad to more than 65,535 characters.
        .map_or(20, |w| (w + 2).clamp(20, 1_000));
    let columns: Vec<&str> = table
        .periods
        .iter()
        .map(String::as_str)
        .chain([total_label])
        .collect();
    let width = columns
        .iter()
        .map(|c| c.chars().count() + 1)
        .max()
        .unwrap_or(0)
        .max(7);
    let separator = format!(
        "    {}",
        "─".repeat(type_width + (width + 1) * columns.len())
    );
    let line = |name: &str, counts: &[usize], total: usize| {
        let mut line = format!("    {name:<type_width$}");
        for count in counts.iter().chain([&total]) {
            line.push_str(&format!(" {count:>width$}"));
        }
        line
    };

    say!("\n  {title}\n");
    let mut header = format!("    {:<type_width$}", ui.col_exam_type());
    for column in &columns {
        header.push_str(&format!(" {column:>width$}"));
    }
    say!("{header}");
    say!("{separator}");
    for row in &table.rows {
        say!(
            "{}",
            line(&printable(&row.exam_type), &row.counts, row.total)
        );
    }
    say!("{separator}");
    say!(
        "{}",
        line(total_label, &table.period_totals, table.grand_total)
    );
    say!();
}

/// One line per day: its exams and images, then what the exams were. Days are
/// far too many to put across a terminal.
fn print_days(ui: UiLang, table: &SummaryTable, images: &SummaryTable) {
    let total_label = ui.col_total();
    let date_width = table
        .periods
        .iter()
        .map(String::as_str)
        .chain([ui.col_exam_date(), total_label])
        .map(|label| label.chars().count())
        .max()
        .unwrap_or(0);
    let total_width = total_label.chars().count().max(5);
    let images_label = ui.col_images();
    let images_width = images_label.chars().count().max(5);

    say!("\n  {}\n", ui.cli_exam_count_by_day());
    say!(
        "    {:<date_width$}  {total_label:>total_width$}  {images_label:>images_width$}",
        ui.col_exam_date()
    );
    for (day, label) in table.periods.iter().enumerate() {
        let types: Vec<String> = table
            .rows
            .iter()
            .filter(|row| row.counts[day] > 0)
            .map(|row| format!("{} {}", printable(&row.exam_type), row.counts[day]))
            .collect();
        say!(
            "    {:<date_width$}  {:>total_width$}  {:>images_width$}  {}",
            printable(label),
            table.period_totals[day],
            images.period_totals[day],
            types.join(", ")
        );
    }
    say!(
        "    {total_label:<date_width$}  {:>total_width$}  {:>images_width$}",
        table.grand_total,
        images.grand_total
    );
    say!();
}

fn print_summary(ui: UiLang, excel: ExcelLang, records: &[&StudyRecord], period: Period) {
    let rule = "─".repeat(50);
    say!("\n{rule}");
    say!("  {}", ui.cli_summary_title(records.len()));
    say!("{rule}");

    if let Some(table) = summary_table(records, excel, period) {
        let images = image_table(&table, records, excel, period);
        match period {
            Period::Month => {
                print_months(ui, ui.cli_exam_count_by_month(), &table);
                print_months(ui, ui.cli_image_count_by_month(), &images);
            }
            Period::Day => print_days(ui, &table, &images),
        }
    }

    let ages = age_counts(records);
    say!("\n  {}", ui.cli_by_age());
    for (label, count) in AGE_LABELS.iter().zip(ages.groups) {
        say!("    {label:<30}  {count:>4}");
    }
    if ages.unknown > 0 {
        say!("    {:<30}  {:>4}", ui.unknown_age(), ages.unknown);
    }
    say!();
}

fn save_error_message(ui: UiLang, error: SaveError) -> String {
    match error {
        SaveError::IsDicom(path) => ui.refuse_dicom_overwrite(&shown(&path)),
        SaveError::IsDirectory(path) => ui.output_is_folder(&shown(&path)),
        SaveError::NotAFile(path) => ui.output_not_a_file(&shown(&path)),
        SaveError::Io(e) => ui.error(&printable(&e.to_string())),
    }
}

/// A path as it is safe to print.
fn shown(path: &Path) -> String {
    printable(&path.to_string_lossy())
}

/// Run the command line interface.
pub fn run(cli: Cli) -> ExitCode {
    let ui = UiLang(cli.ui_lang.unwrap_or_default());
    let excel = ExcelLang(cli.excel_lang.unwrap_or_default());
    let choice = cli.dap_unit.unwrap_or_default();
    let values = cli.dap_values.unwrap_or_default();
    let period = cli.group_by.unwrap_or_default();

    let Some(folder) = cli.folder else {
        complain!("❌  {}", ui.cli_folder_required());
        return ExitCode::from(2);
    };
    // Checked before the scan, which can take minutes.
    let range = match date_range(cli.from.as_deref(), cli.to.as_deref()) {
        Ok(range) if range.is_reversed() => {
            complain!("❌  {}", ui.range_reversed());
            return ExitCode::from(2);
        }
        Ok(range) => range,
        Err(text) => {
            complain!("❌  {}", ui.cli_bad_date(&printable(text)));
            return ExitCode::from(2);
        }
    };
    if !folder.is_dir() {
        complain!("❌  {}", ui.not_a_folder(&shown(&folder)));
        return ExitCode::FAILURE;
    }
    let cancel = AtomicBool::new(false);

    if cli.debug {
        match debug_dump(&folder, cli.debug_count, &cancel) {
            Ok(dump) => {
                let _ = write!(io::stdout(), "\n{}", dump.render(ui, choice));
            }
            Err(_) => return ExitCode::FAILURE,
        }
        complain!("⚠️  {}", ui.debug_privacy());
        return ExitCode::SUCCESS;
    }

    say!("🔍  {}", ui.scanning_path(&shown(&folder)));
    let result = scan(&folder, &cancel, &mut |p| {
        if p.done % PROGRESS_EVERY == 0 {
            say!("{}", ui.cli_progress(p.done, p.studies, p.skipped));
        }
    });
    let Ok(result) = result else {
        return ExitCode::FAILURE;
    };
    let report = &result.report;
    say!(
        "\n  {}",
        ui.scan_done(
            report.files_scanned,
            report.studies_found,
            report.skipped_non_xray,
            report.elapsed.as_secs_f64()
        )
    );
    if !report.skipped_modalities.is_empty() {
        say!("  {}", ui.skipped_modalities(&report.skipped_modalities));
    }
    say!("");
    if report.dose_reports > 0 {
        let added = report.from_reports(choice);
        let line = ui.dose_reports(report.dose_reports, added, report.report_only_studies);
        say!("  {line}\n");
    }
    print_warnings(&report.warnings(ui, choice));

    if result.records.is_empty() {
        say!("⚠️  {}", ui.no_studies());
        say!("    {}", ui.no_studies_tip());
        return ExitCode::FAILURE;
    }

    // Checked before the years are asked for.
    let types = match chosen_types(&result.records, &cli.exam) {
        Ok(types) => types,
        Err(unknown) => {
            let found = named_types(&result.records, excel);
            complain!(
                "❌  {}",
                ui.cli_unknown_exam(&printable(&unknown.join(", ")), &found)
            );
            return ExitCode::from(2);
        }
    };

    let ranged = !range.is_open();
    let mut records = match choose_records(ui, &result.records, cli.year.as_deref(), ranged) {
        Ok(Years::Chosen(records)) => records,
        Ok(Years::Closed) => {
            complain!("{}", ui.cli_aborted());
            return ExitCode::FAILURE;
        }
        Ok(Years::NoneThere) => return ExitCode::from(2),
        Err(e) => {
            complain!("❌  {}", ui.error(&e.to_string()));
            return ExitCode::FAILURE;
        }
    };
    let selection = narrow(&result.records, &mut records, types.as_ref(), &range);
    if let Some(kept) = &selection.types {
        let names: Vec<String> = kept
            .iter()
            .map(|name| printable(&exam_type_for(name, excel)))
            .collect();
        say!(
            "  → {}",
            ui.cli_selected_types(records.len(), &names.join(", "))
        );
    }
    report_date_range(ui, records.len(), &selection);
    if records.is_empty() {
        say!("⚠️  {}", ui.cli_no_studies_after_filter());
        return ExitCode::FAILURE;
    }

    if let Some(limit) = values.limit() {
        let cut = records
            .iter()
            .filter(|r| {
                let daps = r.daps_for(choice).len();
                values.shown(daps) < daps
            })
            .count();
        if cut > 0 {
            complain!("⚠️  {}", ui.warn_more_values(cut, limit));
        }
    }
    let units = AutoUnits::of(records.iter().copied());
    say!("    {}", ui.cli_dap_unit(choice, &units));
    say!("📊  {}", ui.cli_building());
    let bytes = match build_workbook(&records, report, excel, choice, values, period, &selection) {
        Ok(bytes) => bytes,
        Err(e) => {
            complain!("❌  {}", ui.error(&e.to_string()));
            return ExitCode::FAILURE;
        }
    };
    // A script must be able to tell that the file it asked for was not written.
    let mut code = ExitCode::SUCCESS;
    match save_workbook(&bytes, &cli.output) {
        Ok(SaveOutcome::Saved(path)) => {
            say!("✅  {}", ui.saved(&shown(&path), records.len()));
        }
        Ok(SaveOutcome::SavedElsewhere {
            requested,
            actual,
            cause,
        }) => {
            let cause = printable(&cause);
            complain!("❌  {}", ui.locked(&shown(&requested), &cause));
            say!("✅  {}", ui.saved_alternate(&shown(&actual), records.len()));
            code = ExitCode::from(SAVED_UNDER_ANOTHER_NAME);
        }
        Err(error) => {
            complain!("❌  {}", save_error_message(ui, error));
            return ExitCode::FAILURE;
        }
    }
    print_summary(ui, excel, &records, period);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_opens_the_gui() {
        assert!(matches!(parse(os(&["app"])), Launch::Gui(_)));
        assert!(matches!(parse(os(&["app", "-psn_0_1"])), Launch::Gui(_)));
    }

    #[test]
    fn gui_flag_carries_languages_and_folder() {
        let Launch::Gui(o) = parse(os(&["app", "--gui", "--excel-lang", "EN", "/x"])) else {
            panic!("expected the GUI");
        };
        assert_eq!(o.excel_lang, Some(Lang::En));
        assert_eq!(o.ui_lang, None);
        assert_eq!(o.group_by, None);
        assert_eq!(o.folder, Some(PathBuf::from("/x")));

        let Launch::Gui(o) = parse(os(&["app", "--gui", "--group-by", "Day"])) else {
            panic!("expected the GUI");
        };
        assert_eq!(o.group_by, Some(Period::Day));
    }

    #[test]
    fn language_flags_are_independent() {
        let Launch::Cli(cli) = parse(os(&["app", "/x", "--ui-lang=en", "--excel-lang", "it"]))
        else {
            panic!("expected the CLI");
        };
        assert_eq!(cli.ui_lang, Some(Lang::En));
        assert_eq!(cli.excel_lang, Some(Lang::It));
        assert_eq!(cli.output, PathBuf::from(DEFAULT_OUTPUT));
        assert_eq!(cli.debug_count, 10);
    }

    #[test]
    fn help_follows_the_interface_language() {
        let italian = command(UiLang(Lang::It)).render_help().to_string();
        let english = command(UiLang(Lang::En)).render_help().to_string();
        assert!(italian.contains("Opzioni:"), "{italian}");
        assert!(italian.contains("Lingua del file Excel"));
        assert!(english.contains("Options:"), "{english}");
        assert!(english.contains("Excel workbook language"));
        assert_eq!(ui_lang_from_args(&os(&["--ui-lang", "en"])).0, Lang::En);
        assert_eq!(ui_lang_from_args(&os(&["--", "--ui-lang=en"])).0, Lang::It);
    }

    #[test]
    fn year_prompt_repeats_until_valid() {
        let available = vec![("2023".to_string(), 1), ("2024".to_string(), 2)];
        let mut input = io::Cursor::new("1999\n2024\n");
        let selected = prompt_years(UiLang::default(), &available, &mut input)
            .unwrap()
            .unwrap();
        assert_eq!(selected.into_iter().collect::<Vec<_>>(), ["2024"]);

        let mut enter = io::Cursor::new("\n");
        let all = prompt_years(UiLang::default(), &available, &mut enter)
            .unwrap()
            .unwrap();
        assert_eq!(all.len(), 2);

        let mut closed = io::Cursor::new("");
        assert!(
            prompt_years(UiLang::default(), &available, &mut closed)
                .unwrap()
                .is_none()
        );
    }
}
