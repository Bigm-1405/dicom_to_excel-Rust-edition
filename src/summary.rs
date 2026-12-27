//! Aggregations shared by the workbook, the CLI and the GUI.

use std::collections::{BTreeMap, BTreeSet};

use rust_xlsxwriter::ExcelDateTime;
use serde::{Deserialize, Serialize};

use crate::domain;
use crate::i18n::ExcelLang;
use crate::scan::StudyRecord;

/// The period the summaries count exams by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    #[default]
    Month,
    Day,
}

/// Exam counts per type and period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryTable {
    /// `MM/YYYY` or `DD/MM/YYYY`, chronological.
    pub periods: Vec<String>,
    /// What the periods are ordered by: `YYYYMM` or `YYYYMMDD`.
    pub period_keys: Vec<String>,
    /// One per exam type; highest total first, ties alphabetical.
    pub rows: Vec<TypeRow>,
    pub period_totals: Vec<usize>,
    pub grand_total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeRow {
    pub exam_type: String,
    pub counts: Vec<usize>,
    pub total: usize,
}

/// `MM/YYYY` of a study date, or `??/????` if it does not start with a year and
/// a month.
fn month_label(sort_date: &str) -> String {
    let date = day_key(sort_date);
    match date.get(..6) {
        Some(head) if head.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{}/{}", &head[4..], &head[..4])
        }
        _ => "??/????".to_string(),
    }
}

/// Sort key `YYYYMM` for an `MM/YYYY` label.
fn month_key(label: &str) -> String {
    let chars: Vec<char> = label.chars().collect();
    chars[3..].iter().chain(&chars[..2]).collect()
}

/// `YYYYMMDD` for a study date, also from the `YYYY.MM.DD` (or `-`, `/`) that
/// pre-DICOM equipment wrote, which as text would sort out of place. Anything
/// else is returned as it is.
fn day_key(sort_date: &str) -> String {
    let date = sort_date.trim();
    let b = date.as_bytes();
    let separated = b.len() == 10
        && matches!(b[4], b'.' | b'-' | b'/')
        && b[7] == b[4]
        && [0, 1, 2, 3, 5, 6, 8, 9]
            .iter()
            .all(|&i| b[i].is_ascii_digit());
    if separated {
        format!("{}{}{}", &date[..4], &date[5..7], &date[8..])
    } else {
        date.to_string()
    }
}

/// The study's day as `YYYYMMDD`, if it has one a date range can compare.
fn usable_day(sort_date: &str) -> Option<String> {
    let key = day_key(sort_date);
    (key.len() == 8 && key.bytes().all(|b| b.is_ascii_digit())).then_some(key)
}

/// Limits on study dates, on top of the year selection. Each end is a month
/// (`YYYYMM`) or a day (`YYYYMMDD`), both inclusive; `None` leaves it open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DateRange {
    pub from: Option<String>,
    pub to: Option<String>,
}

impl DateRange {
    pub fn is_open(&self) -> bool {
        self.from.is_none() && self.to.is_none()
    }

    /// Whether the start lies after the end, so that nothing can be in it.
    pub fn is_reversed(&self) -> bool {
        match (&self.from, &self.to) {
            // Padded to days: "00" sorts before and "99" after any day.
            (Some(from), Some(to)) => format!("{from:0<8}") > format!("{to:9<8}"),
            _ => false,
        }
    }

    fn holds(&self, day: &str) -> bool {
        // A month bound compares only the year and month of the day.
        let from = self.from.as_deref();
        let to = self.to.as_deref();
        from.is_none_or(|from| &day[..from.len()] >= from)
            && to.is_none_or(|to| &day[..to.len()] <= to)
    }
}

/// Keep the records inside `range`. Returns how many had to be left out because
/// they carry no usable date, so that they can be reported.
pub fn limit_dates(records: &mut Vec<&StudyRecord>, range: &DateRange) -> usize {
    if range.is_open() {
        return 0;
    }
    let mut undated = 0;
    records.retain(|record| match usable_day(&record.sort_date) {
        Some(day) => range.holds(&day),
        None => {
            undated += 1;
            false
        }
    });
    undated
}

/// Keep the records of the exam types in `types`, named as the scan has them
/// (`StudyRecord::exam_type`, so Italian, and empty for exams with no name).
pub fn keep_types(records: &mut Vec<&StudyRecord>, types: &BTreeSet<String>) {
    records.retain(|record| types.contains(&record.exam_type));
}

/// The exam types of the records with the number of each, by name.
pub fn exam_types<'a>(records: impl IntoIterator<Item = &'a StudyRecord>) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for record in records {
        *counts.entry(&record.exam_type).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(name, count)| (name.to_string(), count))
        .collect()
}

/// How the exported studies were picked from those the scan found, so that a
/// workbook holding only some of them can say so.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// Studies before the years, exam types and dates narrowed them.
    pub found: usize,
    /// The years kept, if the year choice left some out.
    pub years: Option<Vec<String>>,
    /// The exam types kept, if the choice of types left studies out.
    pub types: Option<Vec<String>>,
    pub range: DateRange,
    /// Left out by the range for want of a usable date.
    pub undated: usize,
}

/// Apply the choice of exam types and the date range to what the year choice
/// left of `found`, and describe how the three narrowed it.
pub fn narrow(
    found: &[StudyRecord],
    records: &mut Vec<&StudyRecord>,
    types: Option<&BTreeSet<String>>,
    range: &DateRange,
) -> Selection {
    let years = (records.len() < found.len()).then(|| {
        let kept: BTreeSet<String> = records.iter().map(|r| r.year()).collect();
        kept.into_iter().collect()
    });
    let before = records.len();
    if let Some(types) = types {
        keep_types(records, types);
    }
    let by_type = records.len() < before;
    let undated = limit_dates(records, range);
    let types = by_type.then(|| {
        let kept = exam_types(records.iter().copied());
        kept.into_iter().map(|(name, _)| name).collect()
    });
    Selection {
        found: found.len(),
        years,
        types,
        range: range.clone(),
        undated,
    }
}

/// The months or days that have studies, as range bounds, chronological.
pub fn period_choices(records: &[&StudyRecord], period: Period) -> Vec<String> {
    let choices: BTreeSet<String> = records
        .iter()
        .filter_map(|r| usable_day(&r.sort_date))
        .map(|day| match period {
            Period::Month => day[..6].to_string(),
            Period::Day => day,
        })
        .collect();
    choices.into_iter().collect()
}

/// A range bound as people read it: `MM/YYYY` or `DD/MM/YYYY`.
pub fn bound_label(bound: &str) -> String {
    match bound.len() {
        6 => format!("{}/{}", &bound[4..], &bound[..4]),
        _ => domain::format_date(bound),
    }
}

/// A range bound as people type it: `YYYY-MM` or `MM/YYYY` for a month,
/// `YYYY-MM-DD` or `DD/MM/YYYY` for a day. `None` if it is no calendar date.
pub fn parse_bound(text: &str) -> Option<String> {
    let number = |part: &str, digits: std::ops::RangeInclusive<usize>| {
        (digits.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u16>().ok())
            .flatten()
    };
    let text = text.trim();
    let dashed: Vec<&str> = text.split('-').collect();
    let slashed: Vec<&str> = text.split('/').collect();
    let (year, month, day) = match (dashed.as_slice(), slashed.as_slice()) {
        ([year, month], _) | (_, [month, year]) => (year, month, None),
        ([year, month, day], _) | (_, [day, month, year]) => (year, month, Some(day)),
        _ => return None,
    };
    let year = number(year, 4..=4)?;
    let month = u8::try_from(number(month, 1..=2)?).ok()?;
    let day = match day {
        Some(day) => Some(u8::try_from(number(day, 1..=2)?).ok()?),
        None => None,
    };
    // Refuses month 13, 30 February and the like.
    ExcelDateTime::from_ymd(year, month, day.unwrap_or(1)).ok()?;
    Some(match day {
        Some(day) => format!("{year:04}{month:02}{day:02}"),
        None => format!("{year:04}{month:02}"),
    })
}

/// Sort key and label of the period a study date falls in.
fn period_of(sort_date: &str, period: Period) -> (String, String) {
    match period {
        Period::Month => {
            let label = month_label(sort_date);
            (month_key(&label), label)
        }
        Period::Day => {
            let key = day_key(sort_date);
            let label = domain::format_date(&key);
            (key, label)
        }
    }
}

/// `None` when no record has an exam type. Types are written in `lang`.
pub fn summary_table(
    records: &[&StudyRecord],
    lang: ExcelLang,
    period: Period,
) -> Option<SummaryTable> {
    let mut cells: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut labels: BTreeMap<String, String> = BTreeMap::new();
    for record in records.iter().filter(|r| !r.exam_type.is_empty()) {
        let (key, label) = period_of(&record.sort_date, period);
        *cells
            .entry(domain::exam_type_for(&record.exam_type, lang))
            .or_default()
            .entry(key.clone())
            .or_default() += 1;
        labels.insert(key, label);
    }
    if cells.is_empty() {
        return None;
    }

    let (period_keys, periods): (Vec<String>, Vec<String>) = labels.into_iter().unzip();
    let mut rows: Vec<TypeRow> = cells
        .into_iter()
        .map(|(exam_type, by_period)| {
            let counts: Vec<usize> = period_keys
                .iter()
                .map(|key| by_period.get(key).copied().unwrap_or(0))
                .collect();
            let total = counts.iter().sum();
            TypeRow {
                exam_type,
                counts,
                total,
            }
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.total));

    let period_totals: Vec<usize> = (0..periods.len())
        .map(|i| rows.iter().map(|r| r.counts[i]).sum())
        .collect();
    let grand_total = period_totals.iter().sum();
    Some(SummaryTable {
        periods,
        period_keys,
        rows,
        period_totals,
        grand_total,
    })
}

/// `table` counting the images taken instead of the exams: the same types in
/// the same order, and the same periods, so that the two line up.
pub fn image_table(
    table: &SummaryTable,
    records: &[&StudyRecord],
    lang: ExcelLang,
    period: Period,
) -> SummaryTable {
    let mut cells: BTreeMap<(String, String), usize> = BTreeMap::new();
    for record in records.iter().filter(|r| !r.exam_type.is_empty()) {
        let (key, _) = period_of(&record.sort_date, period);
        let exam_type = domain::exam_type_for(&record.exam_type, lang);
        *cells.entry((exam_type, key)).or_default() += record.images_taken;
    }
    let rows: Vec<TypeRow> = table
        .rows
        .iter()
        .map(|row| {
            let counts: Vec<usize> = table
                .period_keys
                .iter()
                .map(|key| {
                    let cell = (row.exam_type.clone(), key.clone());
                    cells.get(&cell).copied().unwrap_or(0)
                })
                .collect();
            let total = counts.iter().sum();
            TypeRow {
                exam_type: row.exam_type.clone(),
                counts,
                total,
            }
        })
        .collect();
    let period_totals: Vec<usize> = (0..table.periods.len())
        .map(|i| rows.iter().map(|r| r.counts[i]).sum())
        .collect();
    SummaryTable {
        periods: table.periods.clone(),
        period_keys: table.period_keys.clone(),
        grand_total: period_totals.iter().sum(),
        rows,
        period_totals,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgeCounts {
    /// In the order of [`domain::AGE_LABELS`].
    pub groups: [usize; 4],
    pub unknown: usize,
}

pub fn age_counts(records: &[&StudyRecord]) -> AgeCounts {
    let mut counts = AgeCounts::default();
    for record in records {
        match record.age {
            Some(group) => counts.groups[group.column()] += 1,
            None => counts.unknown += 1,
        }
    }
    counts
}

/// Years present with their study counts, ascending.
pub fn years(records: &[StudyRecord]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for record in records {
        *counts.entry(record.year()).or_default() += 1;
    }
    counts.into_iter().collect()
}

pub fn filter_years<'a>(
    records: &'a [StudyRecord],
    selected: &BTreeSet<String>,
) -> Vec<&'a StudyRecord> {
    records
        .iter()
        .filter(|r| selected.contains(&r.year()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::AgeGroup;
    use crate::i18n::Lang;

    fn record(date: &str, exam_type: &str, age: Option<AgeGroup>) -> StudyRecord {
        StudyRecord {
            sort_date: date.to_string(),
            date: domain::format_date(date),
            exam_type: exam_type.to_string(),
            age,
            daps_dgycm2: Vec::new(),
            daps_gym2: Vec::new(),
            entrance_only: false,
            report_only: false,
            unread_report: false,
            proven_unit: None,
            auto_unit: Default::default(),
            auto_basis: None,
            report_disagrees: false,
            no_dose: false,
            nested_dose: false,
            shots: Vec::new(),
            images_taken: 0,
        }
    }

    #[test]
    fn table_orders_months_chronologically_and_types_by_total() {
        let records = [
            record("20240115", "RX MANO", None),
            record("20231201", "RX TORACE", Some(AgeGroup::Over60)),
            record("20240116", "RX TORACE", None),
            record("20240117", "", None),
        ];
        let refs: Vec<&StudyRecord> = records.iter().collect();
        let table = summary_table(&refs, ExcelLang(Lang::It), Period::Month).unwrap();
        assert_eq!(table.periods, ["12/2023", "01/2024"]);
        assert_eq!(table.rows[0].exam_type, "RX TORACE");
        assert_eq!(table.rows[0].counts, [1, 1]);
        assert_eq!(table.rows[1].counts, [0, 1]);
        assert_eq!(table.period_totals, [1, 2]);
        assert_eq!(table.grand_total, 3);

        let english = summary_table(&refs, ExcelLang(Lang::En), Period::Month).unwrap();
        assert_eq!(english.rows[0].exam_type, "XR CHEST");

        let ages = age_counts(&refs);
        assert_eq!(ages.groups, [0, 0, 0, 1]);
        assert_eq!(ages.unknown, 3);
    }

    #[test]
    fn days_are_listed_chronologically() {
        let records = [
            record("20240116", "RX TORACE", None),
            record("20231201", "RX TORACE", None),
            record("20240115", "RX MANO", None),
            record("20240115", "RX TORACE", None),
            // No exam type: in the archive, in neither summary.
            record("20240117", "", None),
        ];
        let refs: Vec<&StudyRecord> = records.iter().collect();
        let table = summary_table(&refs, ExcelLang::default(), Period::Day).unwrap();
        assert_eq!(table.periods, ["01/12/2023", "15/01/2024", "16/01/2024"]);
        assert_eq!(table.period_keys, ["20231201", "20240115", "20240116"]);
        assert_eq!(table.rows[0].exam_type, "RX TORACE");
        assert_eq!(table.rows[0].counts, [1, 1, 1]);
        assert_eq!(table.rows[1].counts, [0, 1, 0]);
        assert_eq!(table.period_totals, [1, 2, 1]);
        assert_eq!(table.grand_total, 4);
    }

    #[test]
    fn a_dotted_date_is_the_same_day_and_sorts_in_place() {
        let records = [
            record("20240101", "RX TORACE", None),
            // Same day as the next one, written the old way.
            record("2024.01.15", "RX TORACE", None),
            record("20240115", "RX TORACE", None),
            record("2024-01-05", "RX TORACE", None),
            record("2024.1.5", "RX TORACE", None),
        ];
        let refs: Vec<&StudyRecord> = records.iter().collect();
        let table = summary_table(&refs, ExcelLang::default(), Period::Day).unwrap();
        // The last one is not a date in either form and is shown as written.
        assert_eq!(
            table.periods,
            ["2024.1.5", "01/01/2024", "05/01/2024", "15/01/2024"]
        );
        assert_eq!(table.period_totals, [1, 1, 1, 2]);
    }

    /// The days of a month must add up to that month, for every exam type.
    #[test]
    fn days_add_up_to_months() {
        let types = ["RX TORACE", "RX MANO", "RX PIEDE", ""];
        let records: Vec<StudyRecord> = (0..2000u32)
            .map(|i| {
                let (year, month, day) = (2022 + i % 3, 1 + i * 7 % 12, 1 + i * 13 % 28);
                // Every seventh is written the pre-DICOM way.
                let dot = if i % 7 == 0 { "." } else { "" };
                record(
                    &format!("{year}{dot}{month:02}{dot}{day:02}"),
                    types[i as usize % 4],
                    None,
                )
            })
            .collect();
        let refs: Vec<&StudyRecord> = records.iter().collect();
        let months = summary_table(&refs, ExcelLang::default(), Period::Month).unwrap();
        let days = summary_table(&refs, ExcelLang::default(), Period::Day).unwrap();
        assert_eq!(days.grand_total, months.grand_total);
        assert_eq!(days.grand_total, 1500);
        assert!(days.period_keys.is_sorted());
        let names = |t: &SummaryTable| {
            t.rows
                .iter()
                .map(|r| r.exam_type.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&days), names(&months), "same types in the same order");
        for (row, month_row) in days.rows.iter().zip(&months.rows) {
            for (i, month) in months.periods.iter().enumerate() {
                let sum: usize = days
                    .periods
                    .iter()
                    .zip(&row.counts)
                    .filter(|(day, _)| day.ends_with(month.as_str()))
                    .map(|(_, count)| count)
                    .sum();
                assert_eq!(sum, month_row.counts[i], "{} {month}", row.exam_type);
            }
        }
    }

    /// The dates left in `range`, and how many studies were left out as undated.
    fn limited(dates: &[&str], from: &str, to: &str) -> (Vec<String>, usize) {
        let records: Vec<StudyRecord> = dates.iter().map(|d| record(d, "RX", None)).collect();
        let mut refs: Vec<&StudyRecord> = records.iter().collect();
        let bound = |text: &str| (!text.is_empty()).then(|| parse_bound(text).unwrap());
        let range = DateRange {
            from: bound(from),
            to: bound(to),
        };
        let undated = limit_dates(&mut refs, &range);
        (refs.iter().map(|r| r.sort_date.clone()).collect(), undated)
    }

    #[test]
    fn date_ranges_take_months_and_days_inclusively() {
        let dates = [
            "20240131",
            "20240201",
            "20240229",
            "20240301",
            "2024.02.15",
            "",
            "soon",
        ];
        let all: Vec<String> = dates.iter().map(|d| d.to_string()).collect();
        assert_eq!(
            limited(&dates, "", ""),
            (all, 0),
            "open: nothing is dropped"
        );

        let february = ["20240201", "20240229", "2024.02.15"].map(String::from);
        assert_eq!(
            limited(&dates, "2024-02", "02/2024"),
            (february.to_vec(), 2)
        );
        // Days are inclusive at both ends.
        let (kept, _) = limited(&dates, "01/02/2024", "2024-02-15");
        assert_eq!(kept, ["20240201", "2024.02.15"]);
        // A month at one end and a day at the other.
        let (kept, _) = limited(&dates, "2024-02-29", "2024-03");
        assert_eq!(kept, ["20240229", "20240301"]);
        let (kept, _) = limited(&dates, "", "2024-01");
        assert_eq!(kept, ["20240131"]);
    }

    #[test]
    fn reversed_ranges_are_recognised() {
        let range = |from: &str, to: &str| DateRange {
            from: parse_bound(from),
            to: parse_bound(to),
        };
        assert!(range("2024-04", "2024-03-15").is_reversed());
        assert!(range("2024-03-16", "2024-03-15").is_reversed());
        // 16 to 31 March, and 1 to 15 March.
        assert!(!range("2024-03-16", "2024-03").is_reversed());
        assert!(!range("2024-03", "2024-03-15").is_reversed());
        assert!(!range("2024-03", "2024-03").is_reversed());
        assert!(!range("2024-03", "").is_reversed());
    }

    #[test]
    fn typed_dates_are_checked_against_the_calendar() {
        for (text, bound) in [
            ("2024-03", "202403"),
            ("3/2024", "202403"),
            (" 2024-03-05 ", "20240305"),
            ("5/3/2024", "20240305"),
            ("29/02/2024", "20240229"),
        ] {
            assert_eq!(parse_bound(text).as_deref(), Some(bound), "{text}");
        }
        for text in [
            "",
            "2024",
            "20240305",
            "2024-13",
            "13/2024",
            "30/02/2024",
            "29/02/2023",
            "2024-03-00",
            "24-03-05",
            "2024-03/05",
            "05.03.2024",
            "-2024-03",
            "1800-01",
            "65537-01",
            "2024-300",
        ] {
            assert_eq!(parse_bound(text), None, "{text}");
        }
        assert_eq!(bound_label("202403"), "03/2024");
        assert_eq!(bound_label("20240305"), "05/03/2024");
    }

    #[test]
    fn range_choices_are_the_periods_that_have_studies() {
        let records = [
            record("20240305", "RX", None),
            record("2023.12.01", "", None),
            record("20240305", "RX", None),
            record("20240301", "RX", None),
            record("unknown", "RX", None),
        ];
        let refs: Vec<&StudyRecord> = records.iter().collect();
        assert_eq!(period_choices(&refs, Period::Month), ["202312", "202403"]);
        assert_eq!(
            period_choices(&refs, Period::Day),
            ["20231201", "20240301", "20240305"]
        );
    }

    #[test]
    fn old_style_dates_count_in_their_month() {
        for (date, label) in [
            ("20240115", "01/2024"),
            ("2024.01.15", "01/2024"),
            ("2024-01-15", "01/2024"),
            ("2024/01/15", "01/2024"),
            // A month without a day, and a date with a time after it.
            ("202401", "01/2024"),
            ("20240115120000", "01/2024"),
            // Nothing that gives a year and a month.
            ("2024.1.5", "??/????"),
            ("UNKNOWN", "??/????"),
            ("2024", "??/????"),
            ("", "??/????"),
            ("20é40115", "??/????"),
        ] {
            assert_eq!(month_label(date), label, "{date}");
        }
        let records = [
            record("UNKNOWN", "RX", None),
            record("2024.01.16", "RX", None),
            record("20231201", "RX", None),
            record("20240115", "RX", None),
        ];
        let refs: Vec<&StudyRecord> = records.iter().collect();
        let table = summary_table(&refs, ExcelLang::default(), Period::Month).unwrap();
        assert_eq!(table.periods, ["12/2023", "01/2024", "??/????"]);
        assert_eq!(table.period_totals, [1, 2, 1]);
    }

    #[test]
    fn narrowing_remembers_what_was_left_out() {
        let records = [
            record("20230101", "RX", None),
            record("20240101", "RX", None),
            record("20240201", "RX", None),
            record("2024-soon", "RX", None),
        ];
        let all: Vec<&StudyRecord> = records.iter().collect();
        let open = narrow(&records, &mut all.clone(), None, &DateRange::default());
        assert_eq!(
            open,
            Selection {
                found: 4,
                ..Selection::default()
            }
        );
        let range = DateRange {
            from: parse_bound("2024-02"),
            to: None,
        };
        let mut kept: Vec<&StudyRecord> = all[1..].to_vec();
        let selection = narrow(&records, &mut kept, None, &range);
        assert_eq!(kept.len(), 1);
        assert_eq!(selection.years, Some(vec!["2024".to_string()]));
        assert_eq!((selection.found, selection.undated), (4, 1));
        assert_eq!(selection.range, range);
    }

    #[test]
    fn no_exam_types_means_no_table() {
        let records = [record("20240115", "", None)];
        let refs: Vec<&StudyRecord> = records.iter().collect();
        for period in [Period::Month, Period::Day] {
            assert!(summary_table(&refs, ExcelLang::default(), period).is_none());
        }
    }
}
