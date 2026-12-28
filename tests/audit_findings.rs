//! Tests for the problems an audit found, one or more for each finding (F-nn
//! and DR-n). Each of them failed before its fix.
mod audit_support;
mod common;

use audit_support::*;
use common::{Image, Report};
use dicom_core::{Tag, VR};
use dicom_object::InMemDicomObject;
use dicom_to_excel::domain::AgeGroup;

// >>> F-04
#[test]
fn f04_a_first_file_without_a_date_does_not_drop_the_exam() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            date: "",
            dose: "",
            ..Image::default()
        },
    );
    exam.image(
        "IM2",
        Image {
            time: "101500",
            ..Image::default()
        },
    );
    let result = exam.scan();
    let dates: Vec<&str> = result.records.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(
        dates,
        ["15/01/2023"],
        "studies without a date: {}",
        result.report.studies_without_date
    );
}

#[test]
fn f04_a_first_file_without_an_age_does_not_blank_it() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            age: "",
            time: "101500",
            ..Image::default()
        },
    );
    exam.image(
        "IM2",
        Image {
            age: "070Y",
            time: "101600",
            ..Image::default()
        },
    );
    assert_eq!(exam.scan().records[0].age, Some(AgeGroup::Over60));
}

#[test]
fn f04_a_date_from_a_report_or_a_later_file_is_used() {
    let (told, twice, stamped) = (Folder::new(), Folder::new(), Folder::new());
    let doses: &[(&str, &str)] = &[("1.5e-05", "")];
    // Only the exam's dose report has the date.
    told.image(
        "IM1",
        Image {
            date: "",
            ..Image::default()
        },
    );
    told.report(
        "SR",
        Report {
            doses,
            ..Report::default()
        },
    );
    // No image was saved, and the first of two reports has no date.
    twice.report(
        "SR1",
        Report {
            date: "",
            doses,
            ..Report::default()
        },
    );
    twice.report(
        "SR2",
        Report {
            doses,
            ..Report::default()
        },
    );
    // The first file carries the day on which it was exported.
    stamped.image(
        "IM1",
        Image {
            date: "20260101",
            dose: "",
            ..Image::default()
        },
    );
    stamped.image(
        "IM2",
        Image {
            time: "101500",
            ..Image::default()
        },
    );
    // The first of three has a placeholder for the date and another age.
    let odd = Folder::new();
    odd.image(
        "IM1",
        Image {
            date: "19000101",
            age: "007Y",
            time: "101500",
            ..Image::default()
        },
    );
    odd.image(
        "IM2",
        Image {
            age: "070Y",
            time: "101600",
            ..Image::default()
        },
    );
    odd.image(
        "IM3",
        Image {
            age: "070Y",
            time: "101700",
            ..Image::default()
        },
    );
    let dates = [&told, &twice, &stamped, &odd].map(|f| {
        f.scan()
            .records
            .first()
            .map_or("dropped".to_string(), |r| r.date.clone())
    });
    assert_eq!(dates, ["15/01/2023"; 4]);
    // Its files contradict each other, so the reader has to be told which exam it is.
    let (age, named) = (
        odd.scan().records[0].age,
        notes(&odd.scan()).contains("15/01/2023"),
    );
    assert_eq!(
        (age, named),
        (Some(AgeGroup::Over60), true),
        "age group, and whether the notes name the exam"
    );
}
// <<< F-04

// >>> F-05
#[test]
fn f05_two_patients_without_study_uid_stay_apart() {
    let archive = Folder::new();
    let file = Image {
        study_uid: "",
        date: "20240115",
        device: ["FUJIFILM", "", "", ""],
        ..Image::default()
    };
    archive.image(
        "A/IM000001",
        Image {
            age: "070Y",
            description: "CHEST PA",
            dose: "1.5",
            time: "101500",
            ..file
        },
    );
    archive.image(
        "B/IM000001",
        Image {
            age: "008Y",
            description: "HAND PA",
            dose: "0.4",
            time: "113000",
            ..file
        },
    );
    let result = archive.scan();
    assert_eq!(result.records.len(), 2, "{:#?}", rows(&result));
}

#[test]
fn f05_one_exam_without_study_uid_stays_together() {
    let exam = Folder::new();
    for (name, dose, time) in [
        ("IM1", "1.5", "101500"),
        ("IM2", "2", "101600"),
        ("IM3", "4", "101700"),
    ] {
        exam.image(
            name,
            Image {
                study_uid: "",
                dose,
                time,
                ..Image::default()
            },
        );
    }
    let result = exam.scan();
    assert_eq!(result.records.len(), 1, "{:#?}", rows(&result));
}
// <<< F-05

// >>> F-17
#[test]
fn f17_a_report_of_another_procedure_is_not_an_xray_exam() {
    // An ultrasound; the radiologist's written report quotes an older radiograph.
    let ultrasound = Folder::new();
    ultrasound.image(
        "US1",
        Image {
            modality: "US",
            description: "ABDOMEN",
            dose: "",
            ..Image::default()
        },
    );
    ultrasound.sr(
        "SR",
        BASIC_TEXT_SR,
        STUDY,
        vec![text(
            ("121070", "Findings"),
            "Compared with the radiograph of last week (dose area product 16 dGy.cm2), no change.",
        )],
    );
    // A cone-beam CT, whose dose report holds a dose-area product.
    let cone_beam = Folder::new();
    cone_beam.image(
        "CT1",
        Image {
            modality: "CT",
            description: "MANDIBLE",
            dose: "",
            ..Image::default()
        },
    );
    cone_beam.report(
        "SR",
        Report {
            study_description: "CBCT MANDIBLE",
            doses: &[("1.5e-05", "101500")],
            ..Report::default()
        },
    );
    let found = [ultrasound, cone_beam].map(|f| rows(&f.scan()));
    assert!(found.iter().all(Vec::is_empty), "{found:#?}");
}
// <<< F-17

// >>> F-33
#[test]
fn f33_a_folder_index_is_not_an_exam_without_a_date() {
    let disc = Folder::new();
    disc.image("IM1", Image::default());
    // A DICOMDIR names its class in the file meta group only and has no study at its top level.
    disc.image(
        "DICOMDIR",
        Image {
            class: "1.2.840.10008.1.3.10",
            modality: "",
            study_uid: "",
            date: "",
            age: "",
            description: "",
            dose: "",
            ..Image::default()
        },
    );
    disc.edit("DICOMDIR", |o| {
        o.remove_element(Tag(0x0008, 0x0016));
        o.put(words(Tag(0x0004, 0x1130), VR::CS, "DISK1"));
        let record =
            InMemDicomObject::from_element_iter([words(Tag(0x0004, 0x1430), VR::CS, "IMAGE")]);
        o.put(seq(Tag(0x0004, 0x1220), vec![record]));
    });
    let report = disc.scan().report;
    assert_eq!(
        (report.studies_without_date, report.files_without_uid),
        (0, 0)
    );
}
// <<< F-33

// Further checks of the fixes, beyond the audit's own reproductions.

#[test]
fn an_exam_with_no_date_anywhere_is_left_out_and_counted() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            date: "",
            ..Image::default()
        },
    );
    exam.image(
        "IM2",
        Image {
            date: "",
            ..Image::default()
        },
    );
    let result = exam.scan();
    assert_eq!(
        (result.records.len(), result.report.studies_without_date),
        (0, 1)
    );
}

#[test]
fn f05_the_series_holds_an_exam_together_when_no_study_is_named() {
    let archive = Folder::new();
    let file = Image {
        study_uid: "",
        ..Image::default()
    };
    for (name, series) in [("A/IM1", "1.9.1"), ("B/IM2", "1.9.1"), ("B/IM3", "1.9.2")] {
        archive.image(name, file).edit(name, |o| {
            o.put(words(Tag(0x0020, 0x000E), VR::UI, series));
        });
    }
    let result = archive.scan();
    assert_eq!(result.records.len(), 2);
    let notes = notes(&result);
    assert!(
        notes.contains("grouped by series") && notes.contains(": 3."),
        "{notes}"
    );
}

#[test]
fn f17_the_reader_is_told_how_many_reports_made_no_row() {
    let cone_beam = Folder::new();
    cone_beam.image(
        "CT1",
        Image {
            modality: "CT",
            dose: "",
            ..Image::default()
        },
    );
    cone_beam.report(
        "SR",
        Report {
            doses: &[("1.5e-05", "")],
            ..Report::default()
        },
    );
    let result = cone_beam.scan();
    let said = warnings(&result);
    assert!(
        said.contains("nuclear medicine studies, left out: 1."),
        "{said}"
    );
    let notes = notes(&result);
    assert!(notes.contains("no radiograph, not included: 1."), "{notes}");
}

#[test]
fn f17_an_exam_with_a_radiograph_and_a_ct_keeps_its_row_and_report() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            time: "101500",
            ..Image::default()
        },
    );
    exam.image(
        "CT1",
        Image {
            modality: "CT",
            ..Image::default()
        },
    );
    let doses: &[(&str, &str)] = &[("1.5e-05", "101500"), ("3.0e-05", "101600")];
    exam.report(
        "SR",
        Report {
            doses,
            ..Report::default()
        },
    );
    let result = exam.scan();
    assert_eq!(result.records.len(), 1);
    assert_eq!(result.records[0].daps_dgycm2.len(), 2);
    assert_eq!(result.report.other_procedure_reports, 0);
}

#[test]
fn f33_a_renamed_folder_index_is_known_by_what_it_holds() {
    let disc = Folder::new();
    disc.image("IM1", Image::default());
    disc.image(
        "IM2",
        Image {
            class: "1.2.840.10008.1.3.10",
            modality: "",
            study_uid: "",
            date: "",
            dose: "",
            ..Image::default()
        },
    );
    disc.edit("IM2", |o| {
        o.remove_element(Tag(0x0008, 0x0016));
        let record =
            InMemDicomObject::from_element_iter([words(Tag(0x0004, 0x1430), VR::CS, "IMAGE")]);
        o.put(seq(Tag(0x0004, 0x1220), vec![record]));
    });
    let report = disc.scan().report;
    let counted = (
        report.studies_without_date,
        report.files_without_uid,
        report.skipped_non_xray,
    );
    assert_eq!(counted, (0, 0, 1));
}
