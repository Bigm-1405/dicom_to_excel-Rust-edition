//! Dose reports (structured reports): what they add to a study.

mod common;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use calamine::{Reader, Xlsx};
use common::{Form, Image, Report};
use dicom_to_excel::domain::{AgeGroup, DapUnit, DapValues};
use dicom_to_excel::excel::build_workbook;
use dicom_to_excel::i18n::{ExcelLang, Lang, UiLang};
use dicom_to_excel::scan::{ScanResult, StudyRecord, scan};
use dicom_to_excel::summary::{Period, Selection};

fn scanned(root: &Path) -> ScanResult {
    scan(root, &AtomicBool::new(false), &mut |_| {}).expect("scan")
}

fn cells(record: &StudyRecord) -> Vec<&str> {
    record
        .daps(DapUnit::DGyCm2)
        .iter()
        .map(|dap| dap.cell.as_str())
        .collect()
}

/// `n` as a dose of `n`·10⁻⁵ Gy·m² is written.
fn gy(n: u32) -> String {
    format!("{n}.00e-05 Gy.m2")
}

/// Images of one study, with doses in dGy·cm², taken a minute apart.
fn images(root: &Path, doses: &[&str]) {
    for (i, dose) in doses.iter().enumerate() {
        let time = format!("10{i:02}00");
        common::write_image(
            &root.join(format!("images/IM{i:04}")),
            &Image {
                time: &time,
                dose,
                ..Image::default()
            },
        );
    }
}

#[test]
fn values_no_image_has_are_added_in_every_form_of_report() {
    for form in [Form::Numbers, Form::Text, Form::Words] {
        for syntax in [common::EXPLICIT_LE, common::IMPLICIT_LE, common::DEFLATED] {
            let dir = tempfile::tempdir().unwrap();
            images(dir.path(), &["1", "2"]);
            common::write_report(
                &dir.path().join("report/SR0001"),
                &Report {
                    doses: &[("1e-05", ""), ("2.00e-05", ""), ("3e-05", "")],
                    totals: &["6e-05"],
                    form,
                    syntax,
                    ..Report::default()
                },
            );
            let result = scanned(dir.path());
            let context = format!("{} {syntax}", form as u8);
            assert_eq!(result.records.len(), 1, "{context}");
            // The total is not a value.
            assert_eq!(
                cells(&result.records[0]),
                [gy(1), gy(2), gy(3)],
                "{context}"
            );
            let added: Vec<_> = result.records[0]
                .daps(DapUnit::DGyCm2)
                .iter()
                .map(|dap| dap.from_report)
                .collect();
            assert_eq!(added, [false, false, true], "{context}");
            assert!(!result.records[0].report_only, "{context}");
            let report = &result.report;
            assert_eq!(report.dose_reports, 1, "{context}");
            assert_eq!(report.from_reports(DapUnit::DGyCm2).values, 1, "{context}");
            assert_eq!(report.from_reports(DapUnit::DGyCm2).studies, 1, "{context}");
            assert_eq!(report.skipped_non_xray, 0, "{context}");
            assert_eq!(report.unreadable_files, 0, "{context}");
        }
    }
}

#[test]
fn a_report_that_repeats_the_images_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    // As the devices write them: 0.82 dGy·cm² and "8.2e-06 Gy.m2".
    images(dir.path(), &["0.82", "0.82", "1.1437"]);
    let report = Report {
        doses: &[("8.2e-06", ""), ("8.2e-06", ""), ("1.14e-05", "")],
        totals: &["2.78e-05"],
        ..Report::default()
    };
    common::write_report(&dir.path().join("report/SR0001"), &report);
    // The same report stored twice, and sent again as a new file.
    common::write_report(&dir.path().join("report/SR0002"), &report);
    let result = scanned(dir.path());
    assert_eq!(
        cells(&result.records[0]),
        ["8.20e-06 Gy.m2", "8.20e-06 Gy.m2", "1.14e-05 Gy.m2"]
    );
    assert_eq!(result.report.dose_reports, 2);
    assert_eq!(result.report.from_reports(DapUnit::DGyCm2).values, 0);
}

/// The report states its unit; the images' unit is the user's choice.
#[test]
fn a_reports_unit_is_its_own() {
    let dir = tempfile::tempdir().unwrap();
    images(dir.path(), &["1"]);
    common::write_report(
        &dir.path().join("report/SR0001"),
        &Report {
            doses: &[("100", ""), ("200", "")],
            unit: "mGy.cm2",
            ..Report::default()
        },
    );
    let result = scanned(dir.path());
    let record = &result.records[0];
    assert_eq!(cells(record), [gy(1), gy(2)]);
    // Read as Gy·m², the image's value is another one, so both doses of the
    // report are extra.
    let other: Vec<_> = record
        .daps(DapUnit::GyM2)
        .iter()
        .map(|dap| (dap.cell.as_str(), dap.suspicious, dap.from_report))
        .collect();
    assert_eq!(
        other,
        [
            ("1.00e+00 Gy.m2", true, false),
            ("1.00e-05 Gy.m2", false, true),
            ("2.00e-05 Gy.m2", false, true),
        ]
    );
}

#[test]
fn start_times_place_the_added_values() {
    let dir = tempfile::tempdir().unwrap();
    images(dir.path(), &["2", "4"]); // 10:00 and 10:01
    common::write_report(
        &dir.path().join("report/SR0001"),
        &Report {
            doses: &[
                ("5e-05", "100200"),
                ("3e-05", "100030.5"),
                ("1e-05", "095900"),
                ("4e-05", "100100"),
                ("2e-05", "100000"),
            ],
            ..Report::default()
        },
    );
    let result = scanned(dir.path());
    assert_eq!(
        cells(&result.records[0]),
        [gy(1), gy(2), gy(3), gy(4), gy(5)]
    );
}

#[test]
fn an_exam_with_no_image_is_listed_from_its_report() {
    let dir = tempfile::tempdir().unwrap();
    // Found before the images, and dated after them.
    common::write_report(
        &dir.path().join("a/SR0001"),
        &Report {
            study_uid: "1.2.826.0.9.1",
            date: "20240610",
            age: "",
            birth_date: "20160611",
            study_description: "WRIST LAT",
            doses: &[("2e-05", "101500"), ("1e-05", "101400")],
            ..Report::default()
        },
    );
    common::write_report(
        &dir.path().join("b/SR0002"),
        &Report {
            study_uid: "1.2.826.0.9.2",
            date: "20240611",
            age: "070Y",
            study_description: "RADIOGRAFIA",
            protocol: "CHEST PA",
            doses: &[("3e-05", "")],
            ..Report::default()
        },
    );
    // Only a total: the exam is known, and no value of it.
    common::write_report(
        &dir.path().join("c/SR0003"),
        &Report {
            study_uid: "1.2.826.0.9.3",
            date: "20240612",
            study_description: "HAND",
            totals: &["9e-05"],
            ..Report::default()
        },
    );
    // Says nothing about a dose: not an exam.
    common::write_report(
        &dir.path().join("d/SR0004"),
        &Report {
            study_uid: "1.2.826.0.9.4",
            ..Report::default()
        },
    );
    images(&dir.path().join("e"), &["4"]);
    let result = scanned(dir.path());
    let listed: Vec<_> = result
        .records
        .iter()
        .map(|r| (r.date.as_str(), r.exam_type.as_str(), r.age, r.report_only))
        .collect();
    use AgeGroup::{From1To16, From17To60, Over60};
    assert_eq!(
        listed,
        [
            ("15/01/2023", "RX TORACE PA", Some(From17To60), false),
            // Seven years old until the next day.
            ("10/06/2024", "RX POLSO LL", Some(From1To16), true),
            ("11/06/2024", "RX TORACE PA", Some(Over60), true),
            ("12/06/2024", "RX MANO", Some(From17To60), true),
        ]
    );
    assert_eq!(cells(&result.records[1]), [gy(1), gy(2)]);
    assert_eq!(cells(&result.records[2]), [gy(3)]);
    assert_eq!(cells(&result.records[3]), [""; 0]);
    let report = &result.report;
    assert_eq!(report.report_only_studies, 3);
    assert_eq!(report.studies_found, 4);
    assert_eq!(report.dose_reports, 3);
    // The report with no dose is passed over, as every report was before.
    assert_eq!(report.skipped_non_xray, 1);
}

#[test]
fn a_damaged_report_never_stops_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    for (name, syntax, form) in [
        ("explicit", common::EXPLICIT_LE, Form::Numbers),
        ("implicit", common::IMPLICIT_LE, Form::Numbers),
        ("words", common::EXPLICIT_LE, Form::Words),
    ] {
        let path = dir.path().join(name);
        common::write_report(
            &path,
            &Report {
                doses: &[("1e-05", "101500"), ("2e-05", "101600")],
                totals: &["3e-05"],
                syntax,
                form,
                ..Report::default()
            },
        );
        let whole = std::fs::read(&path).unwrap();
        for end in 0..whole.len() {
            std::fs::write(&path, &whole[..end]).unwrap();
            let result = scanned(&path.parent().unwrap().join("."));
            for record in &result.records {
                assert!(cells(record).len() <= 2, "{name} cut at {end}");
            }
        }
        // Every single byte turned over.
        for at in 132..whole.len() {
            let mut broken = whole.clone();
            broken[at] ^= 0xFF;
            std::fs::write(&path, &broken).unwrap();
            scanned(&path.parent().unwrap().join("."));
        }
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn absurdly_long_numbers_are_survivable() {
    let dir = tempfile::tempdir().unwrap();
    images(dir.path(), &["1"]);
    let long = format!("1.{}e-05", "0".repeat(70_000));
    common::write_report(
        &dir.path().join("report/SR0001"),
        &Report {
            doses: &[(&long, "")],
            form: Form::Words,
            ..Report::default()
        },
    );
    let result = scanned(dir.path());
    assert_eq!(cells(&result.records[0]), [gy(1)]);
}

fn notes_sheet(result: &ScanResult, unit: DapUnit) -> String {
    let records: Vec<&StudyRecord> = result.records.iter().collect();
    let selection = Selection {
        found: records.len(),
        ..Selection::default()
    };
    let bytes = build_workbook(
        &records,
        &result.report,
        ExcelLang(Lang::En),
        unit,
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

/// The device writes Gy·m² in its images: the reports show it.
#[test]
fn a_unit_the_reports_contradict_is_said() {
    let dir = tempfile::tempdir().unwrap();
    images(dir.path(), &["0.00001", "0.00002"]);
    common::write_report(
        &dir.path().join("report/SR0001"),
        &Report {
            doses: &[("1e-05", ""), ("2e-05", "")],
            ..Report::default()
        },
    );
    let result = scanned(dir.path());
    assert_eq!(result.report.unit_doubt(DapUnit::DGyCm2), 1);
    assert_eq!(result.report.unit_doubt(DapUnit::GyM2), 0);
    let said = |unit| {
        result
            .report
            .warnings(UiLang(Lang::En), unit)
            .iter()
            .any(|warning| warning.contains("only in Gy·m²"))
    };
    assert!(said(DapUnit::DGyCm2));
    assert!(!said(DapUnit::GyM2));
    assert!(notes_sheet(&result, DapUnit::DGyCm2).contains("probably wrong"));
    assert!(!notes_sheet(&result, DapUnit::GyM2).contains("probably wrong"));
}

#[test]
fn a_report_value_that_cannot_be_read_is_said() {
    for form in [Form::Numbers, Form::Text, Form::Words] {
        let dir = tempfile::tempdir().unwrap();
        images(dir.path(), &["1"]);
        common::write_report(
            &dir.path().join("report/SR0001"),
            &Report {
                doses: &[("9e-05", "")],
                unit: "R.cm2",
                form,
                ..Report::default()
            },
        );
        let result = scanned(dir.path());
        let context = format!("{}", form as u8);
        assert_eq!(cells(&result.records[0]), [gy(1)], "{context}");
        assert_eq!(result.report.unread_reports, 1, "{context}");
        let warnings = result.report.warnings(UiLang(Lang::En), DapUnit::DGyCm2);
        assert!(
            warnings.iter().any(|w| w.contains("could not be read")),
            "{context}: {warnings:?}"
        );
        assert!(warnings.iter().any(|w| w.contains("SR0001")), "{context}");
        assert!(
            notes_sheet(&result, DapUnit::DGyCm2).contains("missing from this file"),
            "{context}"
        );
    }
}

/// Units devices use, and ones close enough to be confused.
#[test]
fn a_reports_value_is_read_in_every_usual_unit() {
    for (unit, number) in [
        ("uGy.cm2", "100000"),
        ("uGy*m^2", "10"),
        ("Gy m2", "1e-05"),
        ("cGy.m2", "0.001"),
        ("dGy.m2", "0.0001"),
        ("mGy cm2", "100"),
    ] {
        for form in [Form::Numbers, Form::Words] {
            let dir = tempfile::tempdir().unwrap();
            images(dir.path(), &["2"]);
            common::write_report(
                &dir.path().join("report/SR0001"),
                &Report {
                    doses: &[(number, "")],
                    unit,
                    form,
                    ..Report::default()
                },
            );
            let result = scanned(dir.path());
            let context = format!("{unit} {}", form as u8);
            assert_eq!(cells(&result.records[0]), [gy(2), gy(1)], "{context}");
            assert_eq!(result.report.unread_reports, 0, "{context}");
        }
    }
}

/// Two devices, two units: no choice is right for both, and that is said.
#[test]
fn a_folder_that_mixes_units_is_not_told_to_switch() {
    let dir = tempfile::tempdir().unwrap();
    for (name, uid, dose) in [("a", "1.1", "1"), ("b", "1.2", "0.00001")] {
        common::write_image(
            &dir.path().join(format!("images/{name}")),
            &Image {
                study_uid: uid,
                sop_instance: uid,
                dose,
                ..Image::default()
            },
        );
        common::write_report(
            &dir.path().join(format!("report/{name}")),
            &Report {
                study_uid: uid,
                doses: &[("1e-05", "")],
                ..Report::default()
            },
        );
    }
    let result = scanned(dir.path());
    for unit in [DapUnit::DGyCm2, DapUnit::GyM2] {
        assert_eq!(result.report.unit_doubt(unit), 1);
        let warnings = result.report.warnings(UiLang(Lang::En), unit);
        assert!(warnings.iter().any(|w| w.contains("mixes DAP units")));
        let notes = notes_sheet(&result, unit);
        assert!(notes.contains("mixes units"));
        assert!(!notes.contains("probably wrong"));
    }
}
