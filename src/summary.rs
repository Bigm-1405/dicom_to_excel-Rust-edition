//! Aggregations shared by the workbook, the CLI and the GUI.

use std::collections::{BTreeMap, BTreeSet};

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

fn month_label(sort_date: &str) -> String {
    let chars: Vec<char> = sort_date.chars().collect();
    if chars.len() >= 6 {
        let month: String = chars[4..6].iter().collect();
        let year: String = chars[0..4].iter().collect();
        format!("{month}/{year}")
    } else {
        "??/????".to_string()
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
            dap: String::new(),
            multiple_daps: false,
            entrance_only: false,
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
                record(
                    &format!("{year}{month:02}{day:02}"),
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

    #[test]
    fn no_exam_types_means_no_table() {
        let records = [record("20240115", "", None)];
        let refs: Vec<&StudyRecord> = records.iter().collect();
        for period in [Period::Month, Period::Day] {
            assert!(summary_table(&refs, ExcelLang::default(), period).is_none());
        }
    }
}
