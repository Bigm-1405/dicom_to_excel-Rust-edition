//! Aggregations shared by the workbook, the CLI and the GUI.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain;
use crate::i18n::ExcelLang;
use crate::scan::StudyRecord;

/// Exam counts per type (rows) and month (columns).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthlyTable {
    /// `MM/YYYY`, chronological.
    pub months: Vec<String>,
    /// Highest total first; ties alphabetical.
    pub rows: Vec<TypeRow>,
    pub month_totals: Vec<usize>,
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

/// `None` when no record has an exam type. Types are written in `lang`.
pub fn monthly_table(records: &[&StudyRecord], lang: ExcelLang) -> Option<MonthlyTable> {
    let mut cells: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut month_set = BTreeSet::new();
    for record in records.iter().filter(|r| !r.exam_type.is_empty()) {
        let month = month_label(&record.sort_date);
        month_set.insert((month_key(&month), month.clone()));
        *cells
            .entry(domain::exam_type_for(&record.exam_type, lang))
            .or_default()
            .entry(month)
            .or_default() += 1;
    }
    if cells.is_empty() {
        return None;
    }

    let months: Vec<String> = month_set.into_iter().map(|(_, m)| m).collect();
    let mut rows: Vec<TypeRow> = cells
        .into_iter()
        .map(|(exam_type, by_month)| {
            let counts: Vec<usize> = months
                .iter()
                .map(|m| by_month.get(m).copied().unwrap_or(0))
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

    let month_totals: Vec<usize> = (0..months.len())
        .map(|i| rows.iter().map(|r| r.counts[i]).sum())
        .collect();
    let grand_total = month_totals.iter().sum();
    Some(MonthlyTable {
        months,
        rows,
        month_totals,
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
        let table = monthly_table(&refs, ExcelLang(Lang::It)).unwrap();
        assert_eq!(table.months, ["12/2023", "01/2024"]);
        assert_eq!(table.rows[0].exam_type, "RX TORACE");
        assert_eq!(table.rows[0].counts, [1, 1]);
        assert_eq!(table.rows[1].counts, [0, 1]);
        assert_eq!(table.month_totals, [1, 2]);
        assert_eq!(table.grand_total, 3);

        let english = monthly_table(&refs, ExcelLang(Lang::En)).unwrap();
        assert_eq!(english.rows[0].exam_type, "XR CHEST");

        let ages = age_counts(&refs);
        assert_eq!(ages.groups, [0, 0, 0, 1]);
        assert_eq!(ages.unknown, 3);
    }

    #[test]
    fn no_exam_types_means_no_table() {
        let records = [record("20240115", "", None)];
        let refs: Vec<&StudyRecord> = records.iter().collect();
        assert!(monthly_table(&refs, ExcelLang::default()).is_none());
    }
}
