//! How many images each exam took: every shot, whether or not its picture
//! carries a value or was saved at all, and each only once.

mod common;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use calamine::{Data, Reader, Xlsx};
use common::{Image, Report, SECONDARY_CAPTURE};
use dicom_to_excel::domain::{DapChoice, DapValues};
use dicom_to_excel::excel::build_workbook;
use dicom_to_excel::i18n::{ExcelLang, Lang};
use dicom_to_excel::scan::{ScanResult, StudyRecord, scan};
use dicom_to_excel::summary::{Period, Selection};

fn scanned(root: &Path) -> ScanResult {
    scan(root, &AtomicBool::new(false), &mut |_| {}).expect("scan")
}

/// The images counted and the values listed for the only exam of a folder
/// holding these images and dose reports.
fn counted(images: &[Image], reports: &[Report]) -> (usize, usize) {
    let dir = tempfile::tempdir().unwrap();
    for (i, image) in images.iter().enumerate() {
        common::write_image(&dir.path().join(format!("IM{i:04}")), image);
    }
    for (i, report) in reports.iter().enumerate() {
        common::write_report(&dir.path().join(format!("SR{i:04}")), report);
    }
    let result = scanned(dir.path());
    assert_eq!(result.records.len(), 1, "one exam");
    let record = &result.records[0];
    let values = record.daps(record.unit_for(DapChoice::Auto)).len();
    (record.images_taken, values)
}

/// A file of its own with no value, unless one is given.
fn picture<'a>(sop: &'a str, dose: &'a str) -> Image<'a> {
    Image {
        sop_instance: sop,
        dose,
        ..Image::default()
    }
}

fn report<'a>(doses: &'a [(&'a str, &'a str)]) -> Report<'a> {
    Report {
        doses,
        ..Report::default()
    }
}

#[test]
fn a_picture_without_a_value_was_taken_all_the_same() {
    let images = [picture("1.1", "1"), picture("1.2", ""), picture("1.3", "")];
    assert_eq!(counted(&images, &[]), (3, 1));
    // Zero is a value, and is listed.
    let images = [picture("1.1", "0"), picture("1.2", "0")];
    assert_eq!(counted(&images, &[]), (2, 2));
    // Not even a number to tell them apart by: each file is a picture.
    let images = [picture("", ""), picture("", "")];
    assert_eq!(counted(&images, &[]), (2, 0));
}

#[test]
fn one_shot_saved_twice_is_one_image() {
    let at = |image: Image<'static>, time| Image { time, ..image };
    let of = |image: Image<'static>, event| Image { event, ..image };
    let one = |images: &[Image]| counted(images, &[]).0;
    // The same file, with and without its value.
    assert_eq!(one(&[picture("1.1", "1"), picture("1.1", "1")]), 1);
    assert_eq!(one(&[picture("1.1", "1"), picture("1.1", "")]), 1);
    assert_eq!(one(&[picture("1.1", ""), picture("1.1", "")]), 1);
    // A second rendering: the same second, or the same irradiation.
    for second in ["1", ""] {
        let pair = [
            at(picture("1.1", "1"), "101500"),
            at(picture("1.2", second), "101500"),
        ];
        assert_eq!(one(&pair), 1, "{second:?}");
        let pair = [
            of(picture("1.1", "1"), "9.1"),
            of(picture("1.2", second), "9.1"),
        ];
        assert_eq!(one(&pair), 1, "{second:?}");
    }
    // One of the pair does not name the irradiation; either may come first.
    for first_has_it in [true, false] {
        let named = at(of(picture("1.1", ""), "9.1"), "101500");
        let unnamed = at(picture("1.2", ""), "101500");
        let pair = if first_has_it {
            [named, unnamed]
        } else {
            [unnamed, named]
        };
        assert_eq!(one(&pair), 1);
    }
    // Different irradiations in one second are two shots.
    let pair = [
        at(of(picture("1.1", ""), "9.1"), "101500"),
        at(of(picture("1.2", ""), "9.2"), "101500"),
    ];
    assert_eq!(one(&pair), 2);
    // Only one of the two names the irradiation, and either has the value.
    for (named, unnamed) in [("1", ""), ("", "1")] {
        let pair = [
            at(of(picture("1.1", named), "9.1"), "101500"),
            at(picture("1.2", unnamed), "101500"),
        ];
        assert_eq!(one(&pair), 1, "{named:?} {unnamed:?}");
    }
    // Two irradiations in one second and a picture that names neither: it is a
    // copy of one of them, also when it is read first.
    let three = [
        at(picture("1.1", ""), "101500"),
        at(of(picture("1.2", ""), "9.1"), "101500"),
        at(of(picture("1.3", ""), "9.2"), "101500"),
    ];
    assert_eq!(one(&three), 2);
    // Another second, or a time that does not say the second.
    let pair = [
        at(picture("1.1", "1"), "101500"),
        at(picture("1.2", ""), "101501"),
    ];
    assert_eq!(one(&pair), 2);
    let pair = [
        at(picture("1.1", ""), "1015"),
        at(picture("1.2", ""), "1015"),
    ];
    assert_eq!(one(&pair), 2);
}

#[test]
fn a_screenshot_beside_the_radiographs_is_not_an_image() {
    let shot = |dose| Image {
        class: SECONDARY_CAPTURE,
        ..picture("2.1", dose)
    };
    assert_eq!(counted(&[picture("1.1", "1"), shot("")], &[]), (1, 1));
    assert_eq!(counted(&[picture("1.1", ""), shot("")], &[]), (1, 0));
    // Alone it is all there is of the exam: a scanned film.
    assert_eq!(counted(&[shot("")], &[]), (1, 0));
    // Its value is that of the exam, not another exposure.
    assert_eq!(counted(&[picture("1.1", "1"), shot("2")], &[]), (1, 1));
    // Unless no radiograph has one.
    assert_eq!(counted(&[picture("1.1", ""), shot("2")], &[]), (1, 1));
}

#[test]
fn the_report_adds_the_shots_no_picture_stands_for() {
    let three = [
        ("1e-05", "101500"),
        ("2e-05", "101600"),
        ("3e-05", "101700"),
    ];
    // Two pictures of three shots.
    let images = [picture("1.1", "1"), picture("1.2", "2")];
    assert_eq!(counted(&images, &[report(&three)]), (3, 3));
    // None saved at all.
    assert_eq!(counted(&[], &[report(&three)]), (3, 3));
    // The same report sent twice.
    assert_eq!(counted(&images, &[report(&three), report(&three)]), (3, 3));
    // The second picture has no value: the report's second figure is taken to
    // be its own, not a third shot.
    let images = [picture("1.1", "1"), picture("1.2", "")];
    assert_eq!(counted(&images, &[report(&three[..2])]), (2, 2));
    // Three pictures without one and a report of two shots: three.
    let images = [picture("1.1", ""), picture("1.2", ""), picture("1.3", "")];
    assert_eq!(counted(&images, &[report(&three[..2])]), (3, 2));
}

/// A device whose reports and pictures never agree may write the same shots in
/// two ways, so they are not added up. One that does agree elsewhere means
/// another shot by a figure no picture has.
#[test]
fn an_unmatched_figure_is_another_shot_only_from_a_device_that_agrees_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let device = ["MAKER", "MODEL", "ROOM1", "123"];
    let image = |uid: &'static str, sop: &'static str, dose: &'static str| Image {
        study_uid: uid,
        device,
        ..picture(sop, dose)
    };
    for (name, sop) in [("A1", "1.1"), ("A2", "1.2")] {
        common::write_image(&dir.path().join(name), &image("1.2.3", sop, "1"));
    }
    common::write_report(
        &dir.path().join("SRA"),
        &Report {
            study_uid: "1.2.3",
            doses: &[("9e-05", "")],
            ..Report::default()
        },
    );
    let images = |root: &Path| -> Vec<usize> {
        let records = scanned(root).records;
        records.iter().map(|r| r.images_taken).collect()
    };
    assert_eq!(images(dir.path()), [2], "nothing says the device agrees");

    // A second exam of the same device, whose report matches its picture.
    common::write_image(&dir.path().join("B1"), &image("1.2.4", "1.3", "2"));
    common::write_report(
        &dir.path().join("SRB"),
        &Report {
            study_uid: "1.2.4",
            doses: &[("2e-05", "")],
            ..Report::default()
        },
    );
    assert_eq!(images(dir.path()), [3, 1]);
}

/// The rows of one sheet, numbers and text alike.
fn sheet(bytes: Vec<u8>, name: &str) -> Vec<Vec<String>> {
    let mut book: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).expect("open");
    let range = book.worksheet_range(name).expect("sheet");
    range
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Data::Empty => String::new(),
                    other => other.to_string(),
                })
                .collect()
        })
        .collect()
}

fn built(records: &[&StudyRecord], result: &ScanResult, choice: DapChoice) -> Vec<u8> {
    let selection = Selection {
        found: result.records.len(),
        ..Selection::default()
    };
    build_workbook(
        records,
        &result.report,
        ExcelLang(Lang::En),
        choice,
        DapValues::First(1),
        Period::Month,
        &selection,
    )
    .expect("workbook")
}

/// The image table says how many shots there were, whatever unit is forced on
/// the values and however many of them are shown.
#[test]
fn the_image_table_does_not_follow_the_unit_or_the_number_of_values_shown() {
    let dir = tempfile::tempdir().unwrap();
    for (name, sop, dose) in [("A1", "1.1", "1"), ("A2", "1.2", "2")] {
        common::write_image(&dir.path().join(name), &picture(sop, dose));
    }
    common::write_report(
        &dir.path().join("SR"),
        &report(&[("1e-05", ""), ("2e-05", "")]),
    );
    let result = scanned(dir.path());
    let records: Vec<&StudyRecord> = result.records.iter().collect();
    for choice in [DapChoice::Auto, DapChoice::DGyCm2, DapChoice::GyM2] {
        let summary = sheet(built(&records, &result, choice), "Monthly Summary");
        // Title, header, one type, total, an empty row, then the images.
        assert_eq!(summary[5][0], "MONTHLY IMAGE SUMMARY", "{choice:?}");
        assert_eq!(summary[7], ["XR CHEST PA", "2", "2"], "{choice:?}");
    }
}

/// A report line is a picture's if it has its value in either unit. Lines too
/// large to say which unit the device writes leave the choice to the standard,
/// and a wrong choice must not add shots.
#[test]
fn the_count_does_not_depend_on_the_unit_chosen() {
    // Another exam of the same machine proves dGy·cm²; this one's report agrees
    // with its pictures only when they are read as Gy·m².
    let dir = tempfile::tempdir().unwrap();
    let other = "1.2.826.0.1.2";
    common::write_image(&dir.path().join("A1"), &picture("1.1", "1"));
    common::write_report(&dir.path().join("SRA"), &report(&[("1e-05", "")]));
    for (name, sop, dose) in [("B1", "2.1", "2140"), ("B2", "2.2", "3000")] {
        let image = Image {
            study_uid: other,
            ..picture(sop, dose)
        };
        common::write_image(&dir.path().join(name), &image);
    }
    let lines = [("2140", ""), ("3000", "")];
    common::write_report(
        &dir.path().join("SRB"),
        &Report {
            study_uid: other,
            ..report(&lines)
        },
    );
    let mut counts: Vec<usize> = scanned(dir.path())
        .records
        .iter()
        .map(|record| record.images_taken)
        .collect();
    counts.sort();
    assert_eq!(counts, [1, 2]);

    // With no other exam to go by, one line in either unit is enough to tie the
    // report to the pictures: the other two lines are shots of their own.
    let images = [
        picture("1.1", "2140"),
        picture("1.2", "3000"),
        picture("1.3", ""),
    ];
    let lines = [("2140", ""), ("7000", ""), ("8000", "")];
    assert_eq!(counted(&images, &[report(&lines)]).0, 4);
}

/// A report with only the exam's total says nothing of how many shots it was.
#[test]
fn an_exam_of_unknown_size_is_named() {
    let dir = tempfile::tempdir().unwrap();
    common::write_report(
        &dir.path().join("SR"),
        &Report {
            totals: &["5e-05"],
            protocol: "",
            study_description: "HAND",
            ..Report::default()
        },
    );
    let result = scanned(dir.path());
    assert_eq!(result.records.len(), 1);
    assert_eq!(result.records[0].images_taken, 0);
    let records: Vec<&StudyRecord> = result.records.iter().collect();
    let notes = sheet(built(&records, &result, DapChoice::Auto), "Notes");
    let named = notes
        .iter()
        .any(|row| row[0].contains("number of images is unknown") && row[0].contains("XR HAND"));
    assert!(named, "{notes:#?}");
}
