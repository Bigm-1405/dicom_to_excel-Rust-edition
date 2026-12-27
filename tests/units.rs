//! Automatic mode: which unit each exam's DAP is read in, and why.

mod common;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use calamine::{Reader, Xlsx};
use common::{Image, Report};
use dicom_to_excel::domain::{DapChoice, DapUnit, DapValues};
use dicom_to_excel::excel::build_workbook;
use dicom_to_excel::i18n::{ExcelLang, Lang, UiLang};
use dicom_to_excel::scan::{ScanResult, StudyRecord, UnitBasis, scan};
use dicom_to_excel::summary::{Period, Selection};

fn scanned(root: &Path) -> ScanResult {
    scan(root, &AtomicBool::new(false), &mut |_| {}).expect("scan")
}

/// The values an exam lists in automatic mode.
fn cells(record: &StudyRecord) -> Vec<&str> {
    record
        .daps(record.unit_for(DapChoice::Auto))
        .iter()
        .map(|dap| dap.cell.as_str())
        .collect()
}

/// `n` as a dose of `n`·10⁻⁵ Gy·m² is written.
fn gy(n: u32) -> String {
    format!("{n}.00e-05 Gy.m2")
}

/// One exam: its images' raw values, the device that wrote them and, if it
/// has a report, the report's values in Gy·m².
struct Exam<'a> {
    day: u32,
    device: &'a str,
    images: &'a [&'a str],
    report: &'a [&'a str],
}

/// Write the exams; they come back from a scan in the order of their days.
fn exams(root: &Path, exams: &[Exam]) -> ScanResult {
    for exam in exams {
        let uid = format!("1.2.826.0.9.{}", exam.day);
        let date = format!("202401{:02}", exam.day);
        for (i, dose) in exam.images.iter().enumerate() {
            let time = format!("10{i:02}00");
            let instance = format!("{uid}.{i}");
            common::write_image(
                &root.join(format!("{}/IM{i:04}", exam.day)),
                &Image {
                    study_uid: &uid,
                    sop_instance: &instance,
                    date: &date,
                    time: &time,
                    dose,
                    device: ["ACME", "R1", "", exam.device],
                    ..Image::default()
                },
            );
        }
        if !exam.report.is_empty() {
            let doses: Vec<(&str, &str)> = exam.report.iter().map(|v| (*v, "")).collect();
            common::write_report(
                &root.join(format!("{}/SR0001", exam.day)),
                &Report {
                    study_uid: &uid,
                    date: &date,
                    doses: &doses,
                    ..Report::default()
                },
            );
        }
    }
    scanned(root)
}

fn decided(result: &ScanResult) -> Vec<(DapUnit, Option<UnitBasis>)> {
    result
        .records
        .iter()
        .map(|record| (record.auto_unit, record.auto_basis))
        .collect()
}

fn notes_sheet(result: &ScanResult, choice: DapChoice) -> String {
    let records: Vec<&StudyRecord> = result.records.iter().collect();
    let selection = Selection {
        found: records.len(),
        ..Selection::default()
    };
    let bytes = build_workbook(
        &records,
        &result.report,
        ExcelLang(Lang::En),
        choice,
        DapValues::All,
        Period::Month,
        &selection,
    )
    .expect("workbook");
    let mut workbook: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).expect("open");
    let notes = workbook.worksheet_range("Notes").expect("notes sheet");
    notes
        .rows()
        .flatten()
        .map(|cell| cell.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn warnings(result: &ScanResult, choice: DapChoice) -> String {
    result.report.warnings(UiLang(Lang::En), choice).join("\n")
}

use DapUnit::{DGyCm2, GyM2};
use UnitBasis::{Device, Report as OwnReport, Size, Standard};

#[test]
fn an_exams_own_report_decides_its_unit() {
    // The same doses, written the standard way and by a device that writes Gy·m².
    for (images, unit) in [(["1", "2"], DGyCm2), (["0.00001", "0.00002"], GyM2)] {
        let dir = tempfile::tempdir().unwrap();
        let result = exams(
            dir.path(),
            &[Exam {
                day: 1,
                device: "A",
                images: &images,
                report: &["1e-05", "2e-05"],
            }],
        );
        assert_eq!(decided(&result), [(unit, Some(OwnReport))]);
        assert_eq!(cells(&result.records[0]), [gy(1), gy(2)]);
        assert_eq!(result.report.suspicious_doses(DapChoice::Auto), 0);
        assert_eq!(result.report.from_reports(DapChoice::Auto).values, 0);
        assert_eq!(warnings(&result, DapChoice::Auto), "");
        let notes = notes_sheet(&result, DapChoice::Auto);
        assert!(notes.contains("chosen automatically"), "{notes}");
        assert!(
            notes.contains("by the exam's own dose report: 1"),
            "{notes}"
        );
        assert!(!notes.contains("ATTENTION"), "{notes}");
    }
}

#[test]
fn an_exam_without_a_report_follows_its_own_device_only() {
    let dir = tempfile::tempdir().unwrap();
    let result = exams(
        dir.path(),
        &[
            Exam {
                day: 1,
                device: "writes Gy·m²",
                images: &["0.00001"],
                report: &["1e-05"],
            },
            // Three tiny values in all, yet the report, not their size, decides.
            Exam {
                day: 2,
                device: "writes Gy·m²",
                images: &["0.00002", "0.00002"],
                report: &[],
            },
            Exam {
                day: 3,
                device: "standard",
                images: &["3"],
                report: &["3e-05"],
            },
            Exam {
                day: 4,
                device: "standard",
                images: &["4"],
                report: &[],
            },
            Exam {
                day: 5,
                device: "no reports at all",
                images: &["5"],
                report: &[],
            },
        ],
    );
    assert_eq!(
        decided(&result),
        [
            (GyM2, Some(OwnReport)),
            (GyM2, Some(Device)),
            (DGyCm2, Some(OwnReport)),
            (DGyCm2, Some(Device)),
            (DGyCm2, Some(Standard)),
        ]
    );
    let listed: Vec<_> = result.records.iter().flat_map(cells).collect();
    assert_eq!(listed, [gy(1), gy(2), gy(2), gy(3), gy(4), gy(5)]);
    let units = result.report.auto_units;
    assert_eq!((units.dgycm2, units.gym2), (3, 2));
    assert_eq!(
        (
            units.by_report,
            units.by_device,
            units.by_size,
            units.by_standard
        ),
        (2, 2, 0, 1)
    );
    let notes = notes_sheet(&result, DapChoice::Auto);
    assert!(notes.contains("read as already in Gy·m²: 2"), "{notes}");
    assert!(notes.contains("from the same device: 2"), "{notes}");
    assert!(notes.contains("by the DICOM standard: 1"), "{notes}");
}

#[test]
fn a_device_whose_reports_show_both_units_lends_neither() {
    let dir = tempfile::tempdir().unwrap();
    let result = exams(
        dir.path(),
        &[
            Exam {
                day: 1,
                device: "A",
                images: &["1"],
                report: &["1e-05"],
            },
            Exam {
                day: 2,
                device: "A",
                images: &["0.00002"],
                report: &["2e-05"],
            },
            // Read by the standard, and highlighted because it looks odd.
            Exam {
                day: 3,
                device: "A",
                images: &["0.00003"],
                report: &[],
            },
        ],
    );
    assert_eq!(
        decided(&result),
        [
            (DGyCm2, Some(OwnReport)),
            (GyM2, Some(OwnReport)),
            (DGyCm2, Some(Standard)),
        ]
    );
    assert_eq!(result.report.suspicious_doses(DapChoice::Auto), 1);
}

#[test]
fn without_a_report_only_impossible_numbers_change_the_unit() {
    let by_size = |images: &[&str]| {
        let dir = tempfile::tempdir().unwrap();
        let all: Vec<Exam> = images
            .iter()
            .enumerate()
            .map(|(i, _)| Exam {
                day: i as u32 + 1,
                device: "A",
                images: std::slice::from_ref(&images[i]),
                report: &[],
            })
            .collect();
        let result = exams(dir.path(), &all);
        (result.report.auto_units.by_size, result)
    };
    let (guessed, result) = by_size(&["0.00001", "0.00002", "0.00003", "0", ""]);
    assert_eq!(guessed, 3, "zero and no dose tell neither way");
    assert_eq!(decided(&result)[0], (GyM2, Some(Size)));
    let listed: Vec<_> = result.records.iter().flat_map(cells).collect();
    assert_eq!(listed, [gy(1), gy(2), gy(3), "0.00e+00 Gy.m2".to_string()]);
    assert!(warnings(&result, DapChoice::Auto).contains("too small to be dGy·cm²: 3."));
    assert!(notes_sheet(&result, DapChoice::Auto).contains("inferred from the size"));
    // A forced unit is not a guess.
    assert!(!notes_sheet(&result, DapChoice::GyM2).contains("inferred from the size"));
    assert!(!warnings(&result, DapChoice::GyM2).contains("too small"));

    // Two values are too few, and one ordinary value shows the standard is met.
    assert_eq!(by_size(&["0.00001", "0.00002", "0", "0"]).0, 0);
    assert_eq!(by_size(&["0.00001", "0.00002", "0.00003", "1.5"]).0, 0);
    // Possible in both units: the standard stands.
    assert_eq!(by_size(&["0.005", "0.006", "0.007"]).0, 0);
    // Too small to be anything.
    assert_eq!(by_size(&["1e-10", "1e-11", "1e-12"]).0, 0);
}

#[test]
fn zero_and_impossible_report_values_show_no_unit() {
    let dir = tempfile::tempdir().unwrap();
    let result = exams(
        dir.path(),
        &[
            Exam {
                day: 1,
                device: "A",
                images: &["0", "0"],
                report: &["0", "0"],
            },
            // A report that puts the images' dGy·cm² numbers under "Gy.m2"
            // must not turn them into Gy·m².
            Exam {
                day: 2,
                device: "B",
                images: &["1", "2"],
                report: &["1", "2"],
            },
        ],
    );
    assert_eq!(decided(&result), [(DGyCm2, None), (DGyCm2, Some(Standard))]);
    assert_eq!(
        cells(&result.records[1]),
        [
            gy(1),
            gy(2),
            "1.00e+00 Gy.m2".into(),
            "2.00e+00 Gy.m2".into()
        ]
    );
    // And it is pointed out: none of its doses is that of an image.
    assert_eq!(result.report.report_disagrees, 1);
}

#[test]
fn a_report_that_matches_no_image_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let result = exams(
        dir.path(),
        &[
            Exam {
                day: 1,
                device: "A",
                images: &["1"],
                report: &["1e-05", "9e-05"],
            },
            // Some other unit, ten times ours: nothing matches.
            Exam {
                day: 2,
                device: "A",
                images: &["20"],
                report: &["2e-05"],
            },
        ],
    );
    assert_eq!(result.report.report_disagrees, 1);
    for choice in [DapChoice::Auto, DapChoice::DGyCm2] {
        assert!(warnings(&result, choice).contains("matches none of their images: 1."));
        let notes = notes_sheet(&result, choice);
        assert!(notes.contains("Exams: 1 (02/01/2024 "), "{notes}");
    }
}

#[test]
fn a_forced_unit_wins_over_the_reports() {
    let dir = tempfile::tempdir().unwrap();
    let result = exams(
        dir.path(),
        &[Exam {
            day: 1,
            device: "A",
            images: &["0.00001"],
            report: &["1e-05"],
        }],
    );
    let record = &result.records[0];
    assert_eq!(record.unit_for(DapChoice::DGyCm2), DGyCm2);
    assert_eq!(record.unit_for(DapChoice::Auto), GyM2);
    assert!(warnings(&result, DapChoice::DGyCm2).contains("probably wrong"));
    assert!(notes_sheet(&result, DapChoice::DGyCm2).contains("probably wrong"));
    assert!(notes_sheet(&result, DapChoice::DGyCm2).contains("was read as dGy·cm²"));
    assert!(!notes_sheet(&result, DapChoice::Auto).contains("probably wrong"));
}
