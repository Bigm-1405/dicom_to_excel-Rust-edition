//! Workbook layout and safe saving.
//!
//! Every value is written as a string or number cell, never as a formula, so
//! text taken from DICOM tags cannot execute in a spreadsheet program.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rust_xlsxwriter::{
    Color, ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook, Worksheet, XlsxError,
};
use tempfile::NamedTempFile;

use crate::dicom_read;
use crate::domain::{self, AGE_LABELS, DapChoice, DapUnit, DapValues};
use crate::i18n::ExcelLang;
use crate::scan::{AutoUnits, FromReports, ScanReport, StudyRecord, same_shots};
use crate::summary::{Period, Selection, SummaryTable, bound_label, image_table, summary_table};

/// How many exams a note names before it only counts the rest.
const MAX_NAMED: usize = 20;

/// The number the archive sheet's first exam has in a spreadsheet program:
/// two header rows come before it.
const FIRST_ROW: usize = 3;

const BLUE: Color = Color::RGB(0xBDD7EE);
const GREY: Color = Color::RGB(0xD9D9D9);
const LIGHT_BLUE: Color = Color::RGB(0xDAEEF3);
/// Fill of a dose cell that needs checking.
const AMBER: Color = Color::RGB(0xFFE699);

/// Width of the single column of the notes sheet, in characters. It fits an
/// A4 page, for people who print the sheet.
const NOTES_WIDTH: u32 = 90;

/// Doses are numbers, so that they can be added up; the unit is in their format.
const DOSE_FORMAT: &str = "0.00E+00\" Gy.m2\"";

/// Dates are real dates, so that they sort and filter by year.
const DATE_FORMAT: &str = "dd/mm/yyyy";

/// Excel's limit for the height of a row, in points.
const MAX_ROW_HEIGHT: u32 = 409;

/// The name of the temporary file a workbook is written to.
const TEMP_PREFIX: &str = ".dicom_to_excel-";
const TEMP_SUFFIX: &str = ".tmp";

/// A temporary file this old was left by an export that was stopped.
const TEMP_STALE: Duration = Duration::from_secs(24 * 60 * 60);

/// Excel's limit for the text in one cell, in UTF-16 units.
const MAX_CELL_CHARS: usize = 32_767;

/// Excel's limit for the width of a column, in characters.
const MAX_COLUMN_CHARS: u32 = 255;

/// The daily sheet has a column for each exam name, and a sheet has 16,384.
const MAX_DAY_NAMES: usize = 16_000;

/// Pixels per character of column width, as Excel counts it for its default font.
const PIXELS_PER_CHAR: u32 = 7;

const COL_DATE: u16 = 0;
const COL_TYPE: u16 = 1;
const COL_AGE: u16 = 2;
/// The first dose column; the others follow it.
const COL_DOSE: u16 = 6;

/// A sheet has 16,384 columns. No study comes near this many images, but the
/// workbook must still be written if one claims to.
const MAX_DOSE_COLUMNS: usize = 16_000;

/// How many dose columns get a bordered cell in every row, with a value or not.
const BORDERED_DOSE_COLUMNS: u16 = 40;

/// The largest summary table, in cells, whose empty cells are drawn too.
const MAX_TABLE_WITH_BLANKS: usize = 200_000;

fn base_format(size: u32) -> Format {
    Format::new()
        .set_font_name("Arial")
        .set_font_size(size)
        .set_align(FormatAlign::VerticalCenter)
        .set_border(FormatBorder::Thin)
}

fn header_format(background: Color, size: u32) -> Format {
    base_format(size)
        .set_bold()
        .set_font_color(Color::Black)
        .set_background_color(background)
        .set_align(FormatAlign::Center)
}

fn clip(text: &str) -> String {
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_CELL_CHARS
        })
        .collect()
}

/// A bordered cell holding `text`, or left blank when there is nothing to say.
fn write_text(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    text: &str,
    format: &Format,
) -> Result<(), XlsxError> {
    if text.trim().is_empty() {
        sheet.write_blank(row, col, format)?;
    } else {
        sheet.write_string_with_format(row, col, clip(text), format)?;
    }
    Ok(())
}

fn set_width(sheet: &mut Worksheet, col: u16, chars: u32) -> Result<(), XlsxError> {
    sheet.set_column_width_pixels(col, chars.min(MAX_COLUMN_CHARS) * PIXELS_PER_CHAR)?;
    Ok(())
}

/// Build the `.xlsx` in memory. `unit` is how the dose-area products of the
/// records are to be read; the workbook shows them in Gy·m², a column for each
/// of a study's values up to `values`. [`Period::Day`] adds a daily summary
/// sheet; the other sheets are the same either way. If `selection` says that
/// `records` are only some of the studies found, or `values` leaves doses out,
/// the notes sheet starts by saying so.
pub fn build_workbook(
    records: &[&StudyRecord],
    scan: &ScanReport,
    lang: ExcelLang,
    choice: impl Into<DapChoice>,
    values: DapValues,
    period: Period,
    selection: &Selection,
) -> Result<Vec<u8>, XlsxError> {
    let choice = choice.into();
    let text = lang.text();
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name(text.sheet_archive)?;

    // As many dose columns as the study that shows the most values needs.
    let dose_columns = records
        .iter()
        .map(|record| values.shown(record.daps_for(choice).len()))
        .max()
        .unwrap_or(0)
        .clamp(1, MAX_DOSE_COLUMNS);
    let last_col = COL_DOSE + dose_columns as u16 - 1;

    for (col, chars) in [14, 28, 7, 7, 8, 7].into_iter().enumerate() {
        set_width(sheet, col as u16, chars)?;
    }
    // A single dose column has room for its heading.
    let dose_width = if dose_columns == 1 { 40 } else { 17 };
    for col in COL_DOSE..=last_col {
        set_width(sheet, col, dose_width)?;
    }

    // Row 1: group headers.
    let title = header_format(BLUE, 11);
    sheet.merge_range(0, COL_DATE, 0, COL_TYPE, text.title_archive, &title)?;
    sheet.merge_range(0, COL_AGE, 0, COL_AGE + 3, text.group_age, &title)?;
    // A merge needs two cells.
    if dose_columns == 1 {
        sheet.write_string_with_format(0, COL_DOSE, text.group_dose, &title)?;
    } else {
        sheet.merge_range(0, COL_DOSE, 0, last_col, text.group_dose, &title)?;
    }

    // Row 2: column headers.
    let header = header_format(GREY, 9);
    let labels = [
        text.col_date,
        text.col_type,
        AGE_LABELS[0],
        AGE_LABELS[1],
        AGE_LABELS[2],
        AGE_LABELS[3],
    ];
    for (col, label) in labels.into_iter().enumerate() {
        sheet.write_string_with_format(1, col as u16, label, &header)?;
    }
    for (number, col) in (1..).zip(COL_DOSE..=last_col) {
        let label = if dose_columns == 1 {
            "Gy·m²".to_string()
        } else {
            format!("Gy·m² {number}")
        };
        sheet.write_string_with_format(1, col, label, &header)?;
    }
    sheet.set_row_height(0, 20)?;
    sheet.set_row_height(1, 18)?;

    let left = base_format(9).set_align(FormatAlign::Left);
    let center = base_format(9).set_align(FormatAlign::Center);
    let wrapped = base_format(9)
        .set_align(FormatAlign::Center)
        .set_text_wrap();
    let flagged = wrapped.clone().set_background_color(AMBER);
    let day = left.clone().set_num_format(DATE_FORMAT);
    let dose = wrapped.clone().set_num_format(DOSE_FORMAT);
    let flagged_dose = flagged.clone().set_num_format(DOSE_FORMAT);
    let mut suspicious = 0;
    // Studies that have more values than there are columns for.
    let mut cut_short = 0;
    // Values in the sheet that no saved image has.
    let mut from_reports = FromReports::default();

    for (index, record) in records.iter().enumerate() {
        let row = index as u32 + 2;
        // What no calendar has, or Excel cannot hold, stays as it is written.
        match domain::real_date(&record.sort_date)
            .as_deref()
            .and_then(excel_date)
        {
            Some(when) => {
                sheet.write_datetime_with_format(row, COL_DATE, &when, &day)?;
            }
            None => write_text(sheet, row, COL_DATE, &record.date, &left)?,
        }
        let exam_type = domain::exam_type_for(&record.exam_type, lang);
        write_text(sheet, row, COL_TYPE, &exam_type, &left)?;
        let marked = record.age.map(|group| group.column() as u16);
        for offset in 0..4 {
            let mark = if marked == Some(offset) { "X" } else { "" };
            write_text(sheet, row, COL_AGE + offset, mark, &center)?;
        }
        let daps = record.daps_for(choice);
        let shown = values.shown(daps.len()).min(dose_columns);
        cut_short += usize::from(shown < daps.len());
        from_reports.add(&daps[..shown]);
        let mut doses = daps[..shown].iter();
        for col in COL_DOSE..=last_col {
            let dap = doses.next();
            // One exam with thousands of values must not fill every row with
            // thousands of bordered empty cells.
            if dap.is_none() && col - COL_DOSE >= BORDERED_DOSE_COLUMNS {
                break;
            }
            suspicious += usize::from(dap.is_some_and(|dap| dap.suspicious));
            let highlighted = dap.is_some_and(|dap| dap.suspicious || dap.doubtful);
            match dap.and_then(|dap| dap.value) {
                Some(value) => {
                    let format = if highlighted { &flagged_dose } else { &dose };
                    sheet.write_number_with_format(row, col, value, format)?;
                }
                None => {
                    let format = if highlighted { &flagged } else { &wrapped };
                    write_text(sheet, row, col, dap.map_or("", |dap| &dap.cell), format)?;
                }
            }
        }
        sheet.set_row_height(row, 15)?;
    }

    sheet.set_freeze_panes(2, 0)?;
    sheet.autofilter(1, COL_DATE, records.len() as u32 + 1, last_col)?;

    if let Some(table) = summary_table(records, lang, Period::Month) {
        let images = image_table(&table, records, lang, Period::Month);
        write_summary_sheet(workbook.add_worksheet(), &table, &images, lang)?;
    }
    // How many names are too many for a daily sheet, if they are.
    let mut too_many_names = None;
    if period == Period::Day
        && let Some(table) = summary_table(records, lang, Period::Day)
    {
        if table.rows.len() > MAX_DAY_NAMES {
            too_many_names = Some(table.rows.len());
        } else {
            let images = image_table(&table, records, lang, Period::Day);
            write_daily_sheet(workbook.add_worksheet(), &table, &images, lang)?;
        }
    }
    // What has been left out, or may be wrong, comes first.
    // Automatic mode follows the reports, so only a forced unit can be doubted.
    let doubt = choice.fixed().and_then(|unit| {
        let doubted = records.iter().filter(|r| r.unit_doubted(unit)).count();
        let confirmed = records
            .iter()
            .filter(|r| r.unit_doubted(unit.other()))
            .count();
        (doubted > 0).then(|| lang.note_unit_doubt(doubted, confirmed, unit))
    });
    let guessed = match choice {
        DapChoice::Auto => records.iter().filter(|r| r.size_guessed).count(),
        _ => 0,
    };
    let uncertain: Vec<String> = records
        .iter()
        .filter(|r| choice == DapChoice::Auto && r.unit_uncertain)
        .map(|r| format!("{} {}", r.date, domain::exam_type_for(&r.exam_type, lang)))
        .collect();
    let odd: Vec<String> = records
        .iter()
        .filter(|r| r.report_disagrees)
        .map(|r| format!("{} {}", r.date, domain::exam_type_for(&r.exam_type, lang)))
        .collect();
    let unread = records.iter().filter(|r| r.unread_report).count();
    // By the factor between the values as they are read here and the reports.
    let mut factored: BTreeMap<i32, Vec<String>> = BTreeMap::new();
    for r in records.iter().filter(|_| choice != DapChoice::GyM2) {
        if let Some(power) = r.device_factor {
            // Read as Gy·m², a value is 100000 times what it is as dGy·cm².
            let read = choice == DapChoice::Auto && r.auto_unit == DapUnit::GyM2;
            let named = format!("{} {}", r.date, domain::exam_type_for(&r.exam_type, lang));
            factored
                .entry(power + if read { 5 } else { 0 })
                .or_default()
                .push(named);
        }
    }
    let factored: Vec<String> = factored
        .iter()
        .map(|(&power, named)| {
            let times = 10u64.pow(power.unsigned_abs());
            lang.note_device_factor(times, power > 0, named.len(), &listed(named))
        })
        .collect();
    let describe =
        |r: &StudyRecord| format!("{} {}", r.date, domain::exam_type_for(&r.exam_type, lang));
    // Each group as "3+4 (date type)", by the numbers of the sheet's rows.
    let shared: Vec<String> = same_shots(records)
        .iter()
        .map(|group| {
            let rows: Vec<String> = group.iter().map(|&i| (i + FIRST_ROW).to_string()).collect();
            let mut exams: Vec<String> = group.iter().map(|&i| describe(records[i])).collect();
            exams.dedup();
            format!("{} ({})", rows.join("+"), exams.join(", "))
        })
        .collect();
    let picked = |wanted: fn(&StudyRecord) -> bool| -> Vec<String> {
        records
            .iter()
            .filter(|r| wanted(r))
            .map(|r| describe(r))
            .collect()
    };
    let no_dose = picked(|r| r.no_dose);
    // Some values are there, but not one for every image. An exam without any
    // value, or with one that cannot be read, is named for that instead.
    let partial: Vec<String> = records
        .iter()
        .filter(|r| {
            let values = r.daps_for(choice).len();
            !r.no_dose && !r.unreadable_dose && (1..r.images_taken).contains(&values)
        })
        .map(|r| describe(r))
        .collect();
    let contradictory = picked(|r| r.contradictory);
    let mixed = picked(|r| r.mixed_names);
    let indistinct = picked(|r| r.indistinct_doses);
    let conflicting = picked(|r| r.report_conflict);
    let uncounted = picked(|r| r.images_taken == 0 && !r.exam_type.is_empty());
    let nested = picked(|r| r.nested_dose);
    let unreadable_dose = picked(|r| r.unreadable_dose);
    let other_dates: Vec<String> = scan
        .other_with_dose_dates
        .iter()
        .map(|date| domain::format_date(date))
        .collect();
    let left_out: Vec<String> = filtered_note(records.len(), lang, selection)
        .into_iter()
        .chain((cut_short > 0).then(|| lang.note_first_values(dose_columns, cut_short)))
        .chain(too_many_names.map(|names| lang.note_no_daily_sheet(names)))
        .chain(doubt)
        .chain((guessed > 0).then(|| lang.note_size_guess(guessed)))
        .chain(
            (!uncertain.is_empty())
                .then(|| lang.note_unit_uncertain(uncertain.len(), &listed(&uncertain))),
        )
        .chain(
            (!contradictory.is_empty())
                .then(|| lang.note_contradictory(contradictory.len(), &listed(&contradictory))),
        )
        .chain((!mixed.is_empty()).then(|| lang.note_mixed_names(mixed.len(), &listed(&mixed))))
        .chain(factored)
        .chain((!odd.is_empty()).then(|| lang.note_report_disagrees(odd.len(), &listed(&odd))))
        .chain((unread > 0).then(|| lang.note_unread_reports(unread)))
        .chain(
            (scan.unplaced_reports > 0).then(|| lang.note_unplaced_reports(scan.unplaced_reports)),
        )
        .chain((!shared.is_empty()).then(|| lang.note_shared_shots(&listed(&shared))))
        .chain(
            (!conflicting.is_empty())
                .then(|| lang.note_report_conflict(conflicting.len(), &listed(&conflicting))),
        )
        .chain(
            (!indistinct.is_empty())
                .then(|| lang.note_equal_doses(indistinct.len(), &listed(&indistinct))),
        )
        .chain(
            (!unreadable_dose.is_empty()).then(|| {
                lang.note_unreadable_dose(unreadable_dose.len(), &listed(&unreadable_dose))
            }),
        )
        .chain((!no_dose.is_empty()).then(|| lang.note_no_dose(no_dose.len(), &listed(&no_dose))))
        .chain(
            (!partial.is_empty())
                .then(|| lang.note_missing_doses(partial.len(), &listed(&partial))),
        )
        .chain((!nested.is_empty()).then(|| lang.note_nested_dose(nested.len(), &listed(&nested))))
        .chain(
            (!uncounted.is_empty())
                .then(|| lang.note_no_image_count(uncounted.len(), &listed(&uncounted))),
        )
        .chain(
            (scan.other_with_dose > 0)
                .then(|| lang.note_other_with_dose(scan.other_with_dose, &listed(&other_dates))),
        )
        .chain(
            (scan.other_procedure_reports > 0)
                .then(|| lang.note_other_procedure_reports(scan.other_procedure_reports)),
        )
        .chain(
            (scan.studies_without_date > 0).then(|| lang.note_no_date(scan.studies_without_date)),
        )
        .chain((scan.files_without_uid > 0).then(|| lang.note_no_uid(scan.files_without_uid)))
        .chain(
            (scan.unreadable_files > 0).then(|| lang.note_unreadable_files(scan.unreadable_files)),
        )
        .chain((scan.unreadable_dirs > 0).then(|| lang.note_unreadable_dirs(scan.unreadable_dirs)))
        .chain((scan.unfollowed_links > 0).then(|| lang.note_links(scan.unfollowed_links)))
        .chain((scan.truncated_files > 0).then(|| lang.note_truncated_files(scan.truncated_files)))
        .collect();
    let notes = notes(records, lang, choice, suspicious, from_reports);
    write_notes_sheet(workbook.add_worksheet(), &left_out, &notes, lang)?;

    workbook.save_to_buffer()
}

/// The first few of a note's items, and how many more there are.
fn listed(items: &[String]) -> String {
    let mut named = items[..items.len().min(MAX_NAMED)].join("; ");
    if items.len() > MAX_NAMED {
        named.push_str(&format!("; +{}", items.len() - MAX_NAMED));
    }
    named
}

/// Says that studies were left out on purpose, if any were: without it a
/// filtered export is easily taken for the whole archive.
fn filtered_note(kept: usize, lang: ExcelLang, selection: &Selection) -> Option<String> {
    if kept >= selection.found {
        return None;
    }
    let mut parts = vec![lang.note_filtered(kept, selection.found)];
    if let Some(years) = &selection.years {
        parts.push(lang.note_filtered_years(&years.join(", ")));
    }
    if let Some(types) = &selection.types {
        // By the names the workbook uses, each once.
        let names: BTreeSet<String> = types
            .iter()
            .map(|name| match name.as_str() {
                "" => lang.text().no_type.to_string(),
                name => domain::exam_type_for(name, lang),
            })
            .collect();
        let names: Vec<String> = names.into_iter().collect();
        parts.push(lang.note_filtered_types(&listed(&names)));
    }
    if !selection.range.is_open() {
        let from = selection.range.from.as_deref().map(bound_label);
        let to = selection.range.to.as_deref().map(bound_label);
        parts.push(lang.note_filtered_dates(from.as_deref(), to.as_deref()));
    }
    if selection.undated > 0 {
        parts.push(lang.note_filtered_undated(selection.undated));
    }
    Some(parts.join(" "))
}

/// What a reader has to know before trusting the dose column.
fn notes(
    records: &[&StudyRecord],
    lang: ExcelLang,
    choice: DapChoice,
    suspicious: usize,
    from_reports: FromReports,
) -> Vec<String> {
    let text = lang.text();
    let entrance_only = records.iter().filter(|r| r.entrance_only).count();

    let unit_note = match choice {
        DapChoice::DGyCm2 => text.note_unit_dgycm2.to_string(),
        DapChoice::GyM2 => text.note_unit_gym2.to_string(),
        DapChoice::Auto => lang.note_unit_auto(&AutoUnits::of(records.iter().copied())),
    };
    let mut notes = vec![text.note_not_medical.to_string(), unit_note];
    if suspicious > 0 {
        notes.push(lang.note_suspicious_doses(suspicious));
    }
    notes.push(text.note_values.to_string());
    if from_reports.values > 0 {
        notes.push(lang.note_from_reports(from_reports.values, from_reports.studies));
    }
    let report_only = records.iter().filter(|r| r.report_only).count();
    if report_only > 0 {
        notes.push(lang.note_report_only(report_only));
    }
    notes.push(text.note_images.to_string());
    notes.push(text.note_entrance.to_string());
    if entrance_only > 0 {
        notes.push(lang.note_entrance_only(entrance_only));
    }
    notes.push(lang.note_created_with(env!("CARGO_PKG_VERSION")));
    notes
}

fn write_notes_sheet(
    sheet: &mut Worksheet,
    left_out: &[String],
    notes: &[String],
    lang: ExcelLang,
) -> Result<(), XlsxError> {
    let text = lang.text();
    sheet.set_name(text.sheet_notes)?;
    set_width(sheet, 0, NOTES_WIDTH)?;

    sheet.write_string_with_format(0, 0, text.notes_title, &header_format(BLUE, 11))?;
    sheet.set_row_height(0, 22)?;

    let body = base_format(10)
        .set_align(FormatAlign::Left)
        .set_align(FormatAlign::Top)
        .set_text_wrap();
    let highlighted = body.clone().set_background_color(AMBER);
    let lines = left_out
        .iter()
        .map(|note| (note, &highlighted))
        .chain(notes.iter().map(|note| (note, &body)));
    for (row, (note, format)) in (1..).zip(lines) {
        write_text(sheet, row, 0, note, format)?;
        // Row heights are not adjusted by every program that opens the file.
        let lines = note.chars().count().div_ceil(NOTES_WIDTH as usize) as u32;
        sheet.set_row_height(row, (4 + 14 * lines).min(MAX_ROW_HEIGHT))?;
    }
    Ok(())
}

fn write_summary_sheet(
    sheet: &mut Worksheet,
    exams: &SummaryTable,
    images: &SummaryTable,
    lang: ExcelLang,
) -> Result<(), XlsxError> {
    let text = lang.text();
    sheet.set_name(text.sheet_summary)?;

    let columns = monthly_columns(exams, lang);

    let longest_type = exams
        .rows
        .iter()
        .map(|row| row.exam_type.chars().count())
        .chain([text.total.chars().count()])
        .max()
        .unwrap_or(0) as u32;
    set_width(sheet, 0, (longest_type + 4).max(22))?;
    for (index, name) in columns.iter().enumerate() {
        let chars = (name.chars().count() as u32 + 2).max(9);
        set_width(sheet, index as u16 + 1, chars)?;
    }

    let next = write_month_block(sheet, 0, text.summary_title, exams, lang)?;
    // One empty row, then the images.
    write_month_block(sheet, next + 1, text.images_title, images, lang)?;

    sheet.set_freeze_panes(2, 1)?;
    Ok(())
}

fn monthly_columns(table: &SummaryTable, lang: ExcelLang) -> Vec<&str> {
    let mut columns: Vec<&str> = table.periods.iter().map(String::as_str).collect();
    columns.push(lang.text().total);
    columns
}

/// One titled table of exam types by months, from row `top` down. Returns the
/// first row below it.
fn write_month_block(
    sheet: &mut Worksheet,
    top: u32,
    heading: &str,
    table: &SummaryTable,
    lang: ExcelLang,
) -> Result<u32, XlsxError> {
    let text = lang.text();
    let columns = monthly_columns(table, lang);
    let last_col = columns.len() as u16;
    let title = header_format(BLUE, 11);
    sheet.merge_range(top, 0, top, last_col, heading, &title)?;
    sheet.set_row_height(top, 22)?;

    let header = header_format(GREY, 9);
    sheet.write_string_with_format(top + 1, 0, text.col_type, &header)?;
    for (index, name) in columns.iter().enumerate() {
        sheet.write_string_with_format(top + 1, index as u16 + 1, *name, &header)?;
    }
    sheet.set_row_height(top + 1, 18)?;

    let label = base_format(9).set_align(FormatAlign::Left);
    let value = base_format(9).set_align(FormatAlign::Center);
    let blanks = table.rows.len() * table.periods.len() <= MAX_TABLE_WITH_BLANKS;
    let mut row = top + 2;
    for type_row in &table.rows {
        write_text(sheet, row, 0, &type_row.exam_type, &label)?;
        let counts = type_row.counts.iter().copied().chain([type_row.total]);
        for (index, count) in counts.enumerate() {
            let col = index as u16 + 1;
            if count > 0 {
                sheet.write_number_with_format(row, col, count as f64, &value)?;
            } else if blanks {
                sheet.write_blank(row, col, &value)?;
            }
        }
        sheet.set_row_height(row, 15)?;
        row += 1;
    }

    let total_label = label.clone().set_bold().set_background_color(LIGHT_BLUE);
    let total_value = value.clone().set_bold().set_background_color(LIGHT_BLUE);
    sheet.write_string_with_format(row, 0, text.total, &total_label)?;
    let totals = table
        .period_totals
        .iter()
        .copied()
        .chain([table.grand_total]);
    for (index, count) in totals.enumerate() {
        sheet.write_number_with_format(row, index as u16 + 1, count as f64, &total_value)?;
    }
    sheet.set_row_height(row, 15)?;
    Ok(row + 1)
}

/// A `YYYYMMDD` key as a real spreadsheet date, so it sorts and filters.
fn excel_date(key: &str) -> Option<ExcelDateTime> {
    if key.len() != 8 || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: u16 = key[..4].parse().ok()?;
    // The library also takes 31/12/1899, which a spreadsheet shows as
    // "00/01/1900".
    if year < 1900 {
        return None;
    }
    // It rejects dates no calendar has, such as 30 February.
    ExcelDateTime::from_ymd(year, key[4..6].parse().ok()?, key[6..].parse().ok()?).ok()
}

/// Days as rows and exam types as columns: the monthly sheet turned on its
/// side, because a few years of days are far too many to read across.
fn write_daily_sheet(
    sheet: &mut Worksheet,
    exams: &SummaryTable,
    images: &SummaryTable,
    lang: ExcelLang,
) -> Result<(), XlsxError> {
    let text = lang.text();
    sheet.set_name(text.sheet_daily)?;

    set_width(sheet, 0, 14)?;
    for (index, type_row) in exams.rows.iter().enumerate() {
        let chars = (type_row.exam_type.chars().count() as u32 + 2).clamp(9, 24);
        set_width(sheet, index as u16 + 1, chars)?;
    }
    set_width(sheet, exams.rows.len() as u16 + 1, 9)?;

    let next = write_day_block(sheet, 0, text.daily_title, exams, lang)?;
    // One empty row, then the images.
    write_day_block(sheet, next + 1, text.daily_images_title, images, lang)?;

    sheet.set_freeze_panes(2, 1)?;
    Ok(())
}

/// One titled table of days by exam types, from row `top` down. Returns the
/// first row below it.
fn write_day_block(
    sheet: &mut Worksheet,
    top: u32,
    heading: &str,
    table: &SummaryTable,
    lang: ExcelLang,
) -> Result<u32, XlsxError> {
    let text = lang.text();
    let total_col = table.rows.len() as u16 + 1;
    let title = header_format(BLUE, 11);
    sheet.merge_range(top, 0, top, total_col, heading, &title)?;
    sheet.set_row_height(top, 22)?;

    let header = header_format(GREY, 9).set_text_wrap();
    sheet.write_string_with_format(top + 1, 0, text.col_date, &header)?;
    for (index, type_row) in table.rows.iter().enumerate() {
        let name = clip(&type_row.exam_type);
        sheet.write_string_with_format(top + 1, index as u16 + 1, name, &header)?;
    }
    sheet.write_string_with_format(top + 1, total_col, text.total, &header)?;
    sheet.set_row_height(top + 1, 30)?;

    let label = base_format(9).set_align(FormatAlign::Left);
    let date = label.clone().set_num_format(DATE_FORMAT);
    let value = base_format(9).set_align(FormatAlign::Center);
    let blanks = table.rows.len() * table.periods.len() <= MAX_TABLE_WITH_BLANKS;
    let mut row = top + 2;
    for (day, key) in table.period_keys.iter().enumerate() {
        match excel_date(key) {
            Some(when) => sheet.write_datetime_with_format(row, 0, &when, &date)?,
            None => sheet.write_string_with_format(row, 0, clip(&table.periods[day]), &label)?,
        };
        for (index, type_row) in table.rows.iter().enumerate() {
            let col = index as u16 + 1;
            let count = type_row.counts[day];
            if count > 0 {
                sheet.write_number_with_format(row, col, count as f64, &value)?;
            } else if blanks {
                sheet.write_blank(row, col, &value)?;
            }
        }
        sheet.write_number_with_format(row, total_col, table.period_totals[day] as f64, &value)?;
        sheet.set_row_height(row, 15)?;
        row += 1;
    }

    let total_label = label.clone().set_bold().set_background_color(LIGHT_BLUE);
    let total_value = value.clone().set_bold().set_background_color(LIGHT_BLUE);
    sheet.write_string_with_format(row, 0, text.total, &total_label)?;
    let totals = table
        .rows
        .iter()
        .map(|r| r.total)
        .chain([table.grand_total]);
    for (index, count) in totals.enumerate() {
        sheet.write_number_with_format(row, index as u16 + 1, count as f64, &total_value)?;
    }
    sheet.set_row_height(row, 15)?;
    Ok(row + 1)
}

// ── Saving ──────────────────────────────────────────────────────────

#[derive(Debug)]
pub enum SaveOutcome {
    Saved(PathBuf),
    /// The requested file was locked or not writable.
    SavedElsewhere {
        requested: PathBuf,
        actual: PathBuf,
        cause: String,
    },
}

impl SaveOutcome {
    pub fn path(&self) -> &Path {
        match self {
            SaveOutcome::Saved(path) => path,
            SaveOutcome::SavedElsewhere { actual, .. } => actual,
        }
    }
}

#[derive(Debug)]
pub enum SaveError {
    /// The output path names a DICOM file; refusing to destroy source data.
    IsDicom(PathBuf),
    IsDirectory(PathBuf),
    /// A pipe, a device or a socket: writing to it would wait for ever, or a
    /// workbook would take its place.
    NotAFile(PathBuf),
    Io(io::Error),
}

/// True when the error means "someone else holds this file" or "not allowed".
fn is_blocked(error: &io::Error) -> bool {
    use io::ErrorKind::{ExecutableFileBusy, PermissionDenied, ResourceBusy};
    if matches!(
        error.kind(),
        PermissionDenied | ResourceBusy | ExecutableFileBusy
    ) {
        return true;
    }
    // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION, ERROR_USER_MAPPED_FILE:
    // what a workbook left open in Excel produces on Windows.
    cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33 | 1224))
}

/// Whether the program would read the file as DICOM: one that lost its
/// preamble too. Only for a regular file, because this opens it.
fn is_dicom_file(path: &Path) -> bool {
    let mut head = [0u8; 132];
    let magic = File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head[128..] == b"DICM";
    magic || dicom_read::read_header(path).is_ok()
}

/// What a symlink points at, as a plain open() would reach it.
fn resolve(target: &Path) -> io::Result<PathBuf> {
    if target.is_symlink() {
        fs::canonicalize(target)
    } else {
        Ok(target.to_path_buf())
    }
}

/// The folder a file is in.
fn folder_of(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Delete what an export that was stopped while writing left in `folder`, a
/// day or more ago: hidden files as large as a workbook.
fn remove_leftovers(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX));
        // The entry's own metadata does not follow a link: only files go.
        let stale = ours
            && entry.metadata().is_ok_and(|found| {
                found.is_file()
                    && found
                        .modified()
                        .is_ok_and(|then| then.elapsed().is_ok_and(|age| age > TEMP_STALE))
            });
        if stale {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// A temporary file in `folder` that holds `bytes`. It takes the mode of
/// `like`; otherwise, or if there is none, 0666 filtered by the umask.
fn temporary(bytes: &[u8], folder: &Path, like: Option<&Path>) -> io::Result<NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(TEMP_PREFIX).suffix(TEMP_SUFFIX);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = like
            .and_then(|like| fs::metadata(like).ok())
            .map(|m| m.permissions())
            .unwrap_or_else(|| fs::Permissions::from_mode(0o666));
        builder.permissions(permissions);
    }
    #[cfg(not(unix))]
    let _ = like;
    let mut temp = builder.tempfile_in(folder)?;
    // Through the file itself, so that "disk full" does not name this one.
    temp.as_file_mut().write_all(bytes)?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

/// Rename the temporary file to `target`, replacing what is there.
fn move_into(mut temp: NamedTempFile, target: &Path) -> io::Result<()> {
    let mut attempt = 0;
    loop {
        match temp.persist(target) {
            Ok(_) => return Ok(()),
            // Virus scanners and indexers hold files for a moment on Windows.
            Err(failed) if is_blocked(&failed.error) && attempt < 2 => {
                attempt += 1;
                thread::sleep(Duration::from_millis(150 * attempt));
                temp = failed.file;
            }
            Err(failed) => return Err(failed.error),
        }
    }
}

/// Write through a temporary file so a crash or full disk never leaves a
/// truncated workbook behind.
fn write_atomic(bytes: &[u8], target: &Path) -> io::Result<()> {
    let resolved = resolve(target)?;
    let temp = temporary(bytes, folder_of(&resolved), Some(&resolved))?;
    move_into(temp, &resolved)
}

/// `name_<unix seconds>.ext`, with a counter if that already exists.
fn alternate_path(target: &Path, timestamp: u64, attempt: u32) -> PathBuf {
    let stem = target
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut name = format!("{stem}_{timestamp}");
    if attempt > 0 {
        name.push_str(&format!("_{}", attempt + 1));
    }
    if let Some(extension) = target.extension() {
        name.push('.');
        name.push_str(&extension.to_string_lossy());
    }
    target.with_file_name(name)
}

fn save_elsewhere(bytes: &[u8], target: &Path, cause: io::Error) -> Result<SaveOutcome, SaveError> {
    // Written in full before a name is taken: a full disk leaves nothing.
    let temp = temporary(bytes, folder_of(target), None).map_err(SaveError::Io)?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for attempt in 0..100 {
        let candidate = alternate_path(target, timestamp, attempt);
        // Taking the name first means no other file is ever replaced. Not
        // every disk can rename without replacing, or link a file twice.
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(reserved) => {
                drop(reserved);
                return match move_into(temp, &candidate) {
                    Ok(()) => Ok(SaveOutcome::SavedElsewhere {
                        requested: target.to_path_buf(),
                        actual: candidate,
                        cause: cause.to_string(),
                    }),
                    Err(e) => {
                        let _ = fs::remove_file(&candidate);
                        Err(SaveError::Io(e))
                    }
                };
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(SaveError::Io(e)),
        }
    }
    Err(SaveError::Io(cause))
}

/// Save the workbook, falling back to a timestamped name if the target is
/// locked (for example open in Excel) or not writable.
pub fn save_workbook(bytes: &[u8], target: &Path) -> Result<SaveOutcome, SaveError> {
    // Looked at before anything opens it: opening a pipe waits for its other
    // end.
    match fs::metadata(target) {
        Ok(found) if found.is_dir() => {
            return Err(SaveError::IsDirectory(target.to_path_buf()));
        }
        Ok(found) if !found.is_file() => {
            return Err(SaveError::NotAFile(target.to_path_buf()));
        }
        _ => {}
    }
    if is_dicom_file(target) {
        return Err(SaveError::IsDicom(target.to_path_buf()));
    }
    if let Ok(resolved) = resolve(target) {
        remove_leftovers(folder_of(&resolved));
    }
    // Probe first: renaming over a read-only file would silently replace it.
    if target.exists()
        && let Err(e) = OpenOptions::new().write(true).open(target)
    {
        return if is_blocked(&e) {
            save_elsewhere(bytes, target, e)
        } else {
            Err(SaveError::Io(e))
        };
    }
    match write_atomic(bytes, target) {
        Ok(()) => Ok(SaveOutcome::Saved(target.to_path_buf())),
        Err(e) if is_blocked(&e) => save_elsewhere(bytes, target, e),
        Err(e) => Err(SaveError::Io(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alternate_names_add_the_time_and_a_counter() {
        let target = Path::new("/a/Archivio Esami.xlsx");
        assert_eq!(
            alternate_path(target, 42, 0),
            Path::new("/a/Archivio Esami_42.xlsx")
        );
        assert_eq!(
            alternate_path(target, 42, 1),
            Path::new("/a/Archivio Esami_42_2.xlsx")
        );
        assert_eq!(alternate_path(Path::new("out"), 7, 0), Path::new("out_7"));
    }

    #[test]
    fn refuses_to_overwrite_a_dicom_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("IM0001");
        let mut bytes = vec![0u8; 128];
        bytes.extend_from_slice(b"DICM");
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            save_workbook(b"new", &path),
            Err(SaveError::IsDicom(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn writes_and_overwrites_without_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.xlsx");
        for content in [b"first".as_slice(), b"second"] {
            let outcome = save_workbook(content, &path).unwrap();
            assert!(matches!(outcome, SaveOutcome::Saved(_)));
            assert_eq!(fs::read(&path).unwrap(), content);
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn new_files_get_ordinary_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let reference = dir.path().join("reference");
        File::create(&reference).unwrap();
        let path = dir.path().join("out.xlsx");
        save_workbook(b"x", &path).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode(),
            fs::metadata(&reference).unwrap().permissions().mode()
        );
    }

    /// What Excel does on Windows: others may read but not write or delete.
    #[cfg(windows)]
    #[test]
    fn locked_file_falls_back_to_a_timestamped_name() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.xlsx");
        fs::write(&path, b"old").unwrap();
        let _held = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        let outcome = save_workbook(b"new", &path).unwrap();
        let SaveOutcome::SavedElsewhere { actual, .. } = outcome else {
            panic!("expected a fallback");
        };
        assert_eq!(fs::read(actual).unwrap(), b"new");
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }

    /// Root ignores permission bits, so this skips when run as root.
    #[cfg(unix)]
    #[test]
    fn read_only_file_falls_back_to_a_timestamped_name() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.xlsx");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        if OpenOptions::new().write(true).open(&path).is_ok() {
            eprintln!("skipped: this user can write read-only files");
            return;
        }
        let outcome = save_workbook(b"new", &path).unwrap();
        let SaveOutcome::SavedElsewhere { actual, .. } = outcome else {
            panic!("expected a fallback");
        };
        assert_eq!(fs::read(actual).unwrap(), b"new");
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }
}
