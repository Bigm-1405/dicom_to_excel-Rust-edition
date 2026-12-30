//! Tests for the problems an audit found, one or more for each finding (F-nn
//! and DR-n). Each of them failed before its fix.
mod audit_support;
mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use audit_support::*;
use common::{Image, Report, SECONDARY_CAPTURE};
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_object::InMemDicomObject;
use dicom_to_excel::domain::{AgeGroup, DapChoice, DapUnit};
use dicom_to_excel::i18n::{Lang, UiLang};
use dicom_to_excel::scan::ScanResult;

/// Run the program on `source`, writing `target`; nothing is asked.
fn run(source: &Path, target: &Path) -> Output {
    run_with(source, target, &[])
}

fn run_with(source: &Path, target: &Path, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dicom_to_excel"))
        .arg(source)
        .arg("-o")
        .arg(target)
        .args(["--ui-lang", "en"])
        .args(options)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

// >>> F-01
#[test]
fn f01_exam_type_does_not_depend_on_file_names() {
    // Ten identical two-view chest exams; in every second one the names are swapped.
    let archive = Folder::new();
    for n in 0..10 {
        let study_uid = &format!("1.7.{n}");
        let (pa, lat) = if n % 2 == 0 {
            ("IM1", "IM2")
        } else {
            ("IM2", "IM1")
        };
        let exam = Image {
            study_uid,
            ..Image::default()
        };
        archive.image(
            &format!("{n}/{pa}"),
            Image {
                description: "CHEST PA",
                dose: "1.5",
                time: "101500",
                ..exam
            },
        );
        archive.image(
            &format!("{n}/{lat}"),
            Image {
                description: "CHEST LAT",
                dose: "4",
                time: "101600",
                ..exam
            },
        );
    }
    // Each value stands beside its projection, whatever the files are called.
    let expected: Vec<String> = [
        "RX TORACE PA | 16 - 60 | 1.50e-05",
        "RX TORACE LL | 16 - 60 | 4.00e-05",
    ]
    .map(|row| format!("15/01/2023 | {row} | images 1"))
    .into_iter()
    .cycle()
    .take(20)
    .collect();
    assert_eq!(rows(&archive.scan()), expected);
}

#[test]
fn f01_each_projection_and_side_has_its_own_row() {
    let cases: [(&[&str], &[&str]); 8] = [
        (
            &["CHEST PA", "CHEST LAT"],
            &["RX TORACE PA", "RX TORACE LL"],
        ),
        (
            &["CHEST LAT", "CHEST PA"],
            &["RX TORACE LL", "RX TORACE PA"],
        ),
        // Two projections in one description name neither of them.
        (&["TORACE 2 PROIEZIONI PA"], &["RX TORACE"]),
        (&["CHEST PA", "CHEST PA"], &["RX TORACE PA"]),
        (
            &["HAND RIGHT AP", "HAND RIGHT OBL"],
            &["RX MANO DX AP", "RX MANO DX OBL"],
        ),
        (
            &["HAND RIGHT AP", "HAND LEFT AP"],
            &["RX MANO DX AP", "RX MANO SX AP"],
        ),
        (
            &["KNEE AP", "KNEE LAT", "KNEE PATELLA SKYLINE"],
            &[
                "RX GINOCCHIO AP",
                "RX GINOCCHIO LL",
                "RX GINOCCHIO + ROTULA AX",
            ],
        ),
        (
            &["LUMBAR SPINE/HIP RIGHT", "LUMBAR SPINE"],
            &["RX COLONNA LOMBARE + ANCA DX", "RX COLONNA LOMBARE"],
        ),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .map(|(pictures, right)| (pictures, right, row_names(pictures)))
        .filter(|(_, right, found)| found != *right)
        .map(|(pictures, _, found)| format!("{pictures:?} -> {found:?}"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn f01_a_screenshot_or_a_folder_does_not_name_a_described_exam() {
    let (screenshot, folder, report) = (Folder::new(), Folder::new(), Folder::new());
    screenshot.image(
        "IM1",
        Image {
            class: SECONDARY_CAPTURE,
            description: "DOSE SUMMARY",
            dose: "",
            ..Image::default()
        },
    );
    screenshot.image(
        "IM2",
        Image {
            time: "101500",
            ..Image::default()
        },
    );
    folder.image(
        "RX 2024/IM1",
        Image {
            description: "",
            time: "101500",
            ..Image::default()
        },
    );
    folder.image(
        "RX 2024/IM2",
        Image {
            description: "CHEST PA",
            time: "101600",
            ..Image::default()
        },
    );
    // The exam's own dose report knows better than the folder.
    report.image(
        "RX MANO/IM1",
        Image {
            description: "",
            ..Image::default()
        },
    );
    report.report(
        "SR",
        Report {
            protocol: "CHEST PA",
            doses: &[("1.5e-5", "")],
            ..Report::default()
        },
    );
    let types = [screenshot, folder, report].map(|f| {
        let records = f.scan().records;
        records.into_iter().map(|r| r.exam_type).collect::<Vec<_>>()
    });
    // In the folder, the projection of the picture that says nothing is not known.
    assert_eq!(
        types,
        [
            vec!["RX TORACE PA"],
            vec!["RX TORACE", "RX TORACE PA"],
            vec!["RX TORACE PA"],
        ]
    );
}

#[test]
fn f01_two_body_parts_are_two_rows_and_one_row_of_both_is_named_in_the_notes() {
    let archive = Folder::new();
    for (name, study_uid, date, description, time) in [
        ("IM1", "1.1", "20240105", "CHEST PA", "101500"),
        ("IM2", "1.1", "20240105", "KNEE AP", "101600"),
        // Two views of one chest are nothing special.
        ("IM3", "1.2", "20240106", "CHEST PA", "101500"),
        ("IM4", "1.2", "20240106", "CHEST LAT", "101600"),
    ] {
        archive.image(
            name,
            Image {
                study_uid,
                date,
                description,
                time,
                ..Image::default()
            },
        );
    }
    let result = archive.scan();
    let types: Vec<&str> = result
        .records
        .iter()
        .map(|r| r.exam_type.as_str())
        .collect();
    assert_eq!(
        types,
        [
            "RX TORACE PA",
            "RX GINOCCHIO AP",
            "RX TORACE PA",
            "RX TORACE LL"
        ]
    );
    let said = notes(&result);
    let named = ["05/01/2024", "06/01/2024"].map(|date| said.contains(date));
    assert_eq!(named, [false, false], "exams named in the notes");

    // A screenshot with the only dose is the whole exam's: chest and knee stay on one row.
    let one = Folder::new();
    for (name, class, description, dose) in [
        ("IM1", None, "CHEST PA", ""),
        ("IM2", None, "KNEE AP", ""),
        ("IM3", Some(SECONDARY_CAPTURE), "", "5"),
    ] {
        let exam = Image {
            study_uid: "1.3",
            date: "20240107",
            description,
            dose,
            ..Image::default()
        };
        let class = class.unwrap_or(exam.class);
        one.image(name, Image { class, ..exam });
    }
    let result = one.scan();
    assert_eq!(result.records.len(), 1);
    assert!(notes(&result).contains("07/01/2024"));
}
// <<< F-01

// >>> ORDER
#[test]
fn order_renaming_the_files_changes_nothing() {
    // Some are equal, and some files have none.
    const TIMES: [&str; 8] = [
        "080000", "081500", "101500", "101500", "101500", "113000", "", "",
    ];
    const SOPS: [&str; 8] = [
        "1.5.1", "1.5.2", "1.5.3", "1.5.4", "1.5.5", "1.5.6", "1.5.7", "1.5.8",
    ];
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let (mut changed, mut example) = (0, String::new());
    for _ in 0..200 {
        // Up to three exams. Some files lack the date, the age, the name or the dose.
        let count = 2 + below(7);
        let pictures: Vec<Image> = (0..count)
            .map(|i| Image {
                study_uid: ["1.1", "1.2", "1.3"][below(3)],
                date: ["20240105", "20240105", ""][below(3)],
                description: ["CHEST PA", "CHEST LAT", "HAND AP", ""][below(4)],
                age: ["045Y", ""][below(2)],
                dose: ["1.5", "0.4", "2", ""][below(4)],
                time: TIMES[i],
                sop_instance: SOPS[i],
                ..Image::default()
            })
            .collect();
        let mut names: Vec<usize> = (0..count).collect();
        let scan_as_named = |names: &[usize]| {
            let archive = Folder::new();
            for (picture, name) in pictures.iter().zip(names) {
                archive.image(&format!("IM{name}"), *picture);
            }
            // One exam has two dose reports that do not say when the exposures started.
            for (value, name) in ["3e-05", "4e-05"].iter().zip(names) {
                let report = Report {
                    study_uid: "1.1",
                    date: "20240105",
                    doses: &[(value, "")],
                    ..Report::default()
                };
                archive.report(&format!("SR{name}"), report);
            }
            rows(&archive.scan())
        };
        let before = scan_as_named(&names);
        for i in (1..count).rev() {
            names.swap(i, below(i + 1));
        }
        let after = scan_as_named(&names);
        if before != after {
            changed += 1;
            example = format!("{before:#?}\nbecame\n{after:#?}");
        }
    }
    assert_eq!(
        changed, 0,
        "of 200 archives changed when their files were renamed, such as:\n{example}"
    );
}
// <<< ORDER

// >>> F-02
#[test]
fn f02_a_slash_does_not_cut_the_exam_name() {
    let cases = [
        ("RX MANO DX/SX", "RX MANO DX/SX"),
        (
            "RX GINOCCHIO DX/SX SOTTO CARICO",
            "RX GINOCCHIO SOTTO CARICO DX/SX",
        ),
        ("RX TORACE AP/LL", "RX TORACE"),
        ("RX BACINO/ANCHE", "RX BACINO + ANCA DX/SX"),
        (
            "RX COLONNA CERVICALE/LOMBARE AP",
            "RX COLONNA CERVICALE + COLONNA LOMBARE AP",
        ),
        // Already right, and must stay so: parts that repeat each other, also in two languages.
        ("FOOT/FOOT AP/STYLE_M", "RX PIEDE AP"),
        ("LOWER EXTREMITY/ANKLE LAT/STYLE_M", "RX CAVIGLIA LL"),
        ("SPINE/CERVICAL SPINE LAT", "RX COLONNA CERVICALE LL"),
        ("TORACE/CHEST PA", "RX TORACE PA"),
        ("RX TORACE/TORACE PA", "RX TORACE PA"),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .map(|(raw, right)| (raw, right, named(&[raw])))
        .filter(|(_, right, found)| found != *right)
        .map(|(raw, _, found)| format!("{raw} -> {found}"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< F-02

// >>> F-03
#[test]
fn f03_a_rounded_image_value_is_the_same_exposure() {
    let mut wrong = Vec::new();
    for (image, report) in [
        ("0.8", "8.21e-06"),
        ("0.13", "1.25e-06"),
        ("0.08", "7.6e-07"),
        ("0.825", "8.2e-06"),
        ("0.02", "2.42e-07"),
    ] {
        // Two exposures, two saved images, one report that lists both.
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                dose: "1.5",
                time: "101500",
                ..Image::default()
            },
        );
        exam.image(
            "IM2",
            Image {
                dose: image,
                time: "101600",
                ..Image::default()
            },
        );
        exam.report(
            "SR",
            Report {
                doses: &[("1.5e-05", "101500"), (report, "101600")],
                ..Report::default()
            },
        );
        let result = exam.scan();
        // Rounding is no contradiction, so there is nothing to report about this exam either.
        let named = notes(&result).contains("15/01/2023");
        if (
            doses(&result.records[0]).len(),
            result.records[0].images_taken,
            named,
        ) != (2, 2, false)
        {
            wrong.push(format!(
                "image {image}, report {report}: {}, named in the notes: {named}",
                rows(&result)[0]
            ));
        }
    }
    // Already right, and must stay so: rounding says nothing about the unit. Read in Gy·m2, "0.0" can be anything up
    // to 0.05, so it would agree with every report, and this exam would come out 100,000 times too high.
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "0.0102",
            time: "101500",
            ..Image::default()
        },
    );
    exam.image(
        "IM2",
        Image {
            dose: "0.0",
            time: "101600",
            ..Image::default()
        },
    );
    exam.report(
        "SR",
        Report {
            doses: &[("7.15e-03", "101900")],
            ..Report::default()
        },
    );
    let result = exam.scan();
    if !doses(&result.records[0])[0].starts_with("1.02e-07") {
        wrong.push(format!(
            "image 0.0 taken as proof of Gy·m2: {}",
            rows(&result)[0]
        ));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn f03_a_zero_on_an_image_does_not_hide_the_reports_value() {
    // The second image says 0, the report 8.21e-06 for the same second: one exposure, 8.21e-06.
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "1.5",
            time: "101500",
            ..Image::default()
        },
    );
    exam.image(
        "IM2",
        Image {
            dose: "0",
            time: "101600",
            ..Image::default()
        },
    );
    exam.report(
        "SR",
        Report {
            doses: &[("1.5e-05", "101500"), ("8.21e-06", "101600")],
            ..Report::default()
        },
    );
    let result = exam.scan();
    let listed = doses(&result.records[0]);
    let right = listed.len() == 2
        && listed[1].starts_with("8.21e-06")
        && result.records[0].images_taken == 2;
    assert!(right, "{}", rows(&result)[0]);
}
// <<< F-03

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

// >>> F-06
#[test]
fn f06_a_dose_screenshot_is_not_an_exposure() {
    let found = [["1.5", "2"], ["", ""]].map(|doses| {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                dose: doses[0],
                time: "101500",
                ..Image::default()
            },
        );
        exam.image(
            "IM2",
            Image {
                dose: doses[1],
                time: "101600",
                ..Image::default()
            },
        );
        // The screen that sums up the exam: 1.5 + 2.
        exam.image(
            "IM3",
            Image {
                class: SECONDARY_CAPTURE,
                dose: "3.5",
                time: "101700",
                ..Image::default()
            },
        );
        rows(&exam.scan()).remove(0)
    });
    // In the second exam it has the only value there is. It still is no picture of the patient.
    let expected = ["1.50e-05, 2.00e-05", "3.50e-05"]
        .map(|doses| format!("15/01/2023 | RX TORACE PA | 16 - 60 | {doses} | images 2"));
    assert_eq!(found, expected);
}

#[test]
fn f06_a_composite_that_names_its_shots_is_not_an_exposure() {
    // Irradiation Event UID may hold several values: IM3 is made of both shots.
    let found = ["3.5", ""].map(|dose| {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                dose: "1.5",
                time: "101500",
                event: "1.9.1",
                ..Image::default()
            },
        );
        exam.image(
            "IM2",
            Image {
                dose: "2",
                time: "101502",
                event: "1.9.2",
                ..Image::default()
            },
        );
        exam.image(
            "IM3",
            Image {
                dose,
                time: "101503",
                event: "1.9.1\\1.9.2",
                ..Image::default()
            },
        );
        rows(&exam.scan()).remove(0)
    });
    let expected = "15/01/2023 | RX TORACE PA | 16 - 60 | 1.50e-05, 2.00e-05 | images 2";
    assert_eq!(
        found, [expected; 2],
        "a composite with a value, and one without"
    );
}
// <<< F-06

// >>> F-07
#[test]
fn f07_an_exam_total_is_never_an_exposure() {
    let mut wrong = Vec::new();
    for (concept, inside) in [
        (("X1", "Cumulative Dose Area Product"), ACCUMULATED),
        (("X1", "Accumulated Dose Area Product"), ACCUMULATED),
        // The plain dose code, but in the container of accumulated data.
        (DAP, ACCUMULATED),
        (("X1", "Study Dose Area Product"), ("X2", "Summary")),
        (
            ("X1", "Dose Area Product (all exposures)"),
            ("X2", "Summary"),
        ),
    ] {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                dose: "1.5",
                time: "101500",
                ..Image::default()
            },
        );
        exam.image(
            "IM2",
            Image {
                dose: "2",
                time: "101600",
                ..Image::default()
            },
        );
        exam.sr(
            "SR",
            XRAY_DOSE_SR,
            STUDY,
            vec![
                container(inside, vec![number(concept, "3.5e-05", "Gy.m2")]),
                container(
                    EVENT,
                    vec![number(DAP, "1.5e-05", "Gy.m2"), started("20230115101500")],
                ),
                container(
                    EVENT,
                    vec![number(DAP, "2.0e-05", "Gy.m2"), started("20230115101600")],
                ),
            ],
        );
        let result = exam.scan();
        if (
            doses(&result.records[0]).len(),
            result.records[0].images_taken,
        ) != (2, 2)
        {
            wrong.push(format!(
                "{:?} in {:?}: {}",
                concept.1,
                inside.1,
                rows(&result)[0]
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< F-07

// >>> F-08
#[test]
fn f08_fluoroscopy_is_not_counted_twice() {
    // By the DICOM definition an image's value includes the screening before it (here 1e-05).
    let picture = Image {
        modality: "RF",
        class: "1.2.840.10008.5.1.4.1.1.12.2",
        description: "ESOPHAGUS",
        ..Image::default()
    };
    let screening = ("1e-05", "101500");
    let (shot, second) = (("2e-05", "101510"), ("2.5e-05", "101600"));
    let (image, last) = (("3", "101510"), ("2.5", "101600"));
    let mut wrong = Vec::new();
    for (what, images, lines, expected, contradiction) in [
        (
            "screening and two shots",
            vec![image, last],
            vec![screening, shot, second],
            (5.5e-5, 3),
            false,
        ),
        (
            "screening and one shot",
            vec![image],
            vec![screening, shot],
            (3e-5, 2),
            false,
        ),
        // This report leaves out the screening, so its value for the shot is too low.
        (
            "a report without the screening",
            vec![image, last],
            vec![shot, second],
            (5.5e-5, 2),
            true,
        ),
        // Nothing ties the first image to a line. The sum may be chance: list every value, and name the exam.
        (
            "images without a time",
            vec![("3", ""), ("2.5", "")],
            vec![screening, shot, second],
            (8.5e-5, 4),
            true,
        ),
    ] {
        let exam = Folder::new();
        for (n, (dose, time)) in images.into_iter().enumerate() {
            exam.image(
                &format!("IM{n}"),
                Image {
                    dose,
                    time,
                    ..picture
                },
            );
        }
        exam.report(
            "SR",
            Report {
                doses: &lines,
                totals: &["5.5e-05"],
                ..Report::default()
            },
        );
        let result = exam.scan();
        let value = |cell: &String| cell.split(' ').next().unwrap().parse::<f64>().unwrap();
        let sum: f64 = doses(&result.records[0]).iter().map(value).sum();
        // The last two exams have something to be checked, and have to be named.
        let named = notes(&result).contains("15/01/2023");
        if (sum - expected.0).abs() > 1e-9
            || result.records[0].images_taken != expected.1
            || named != contradiction
        {
            wrong.push(format!(
                "{what}: {}, named in the notes: {named}",
                rows(&result)[0]
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< F-08

// >>> F-09
#[test]
fn f09_an_unknown_time_does_not_merge_two_exposures() {
    let mut wrong = Vec::new();
    for time in ["000000", "1015", "10"] {
        // Two shots by hand technique: same settings, same dose.
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                dose: "0.5",
                time,
                sop_instance: "1.1.1",
                instance_number: "1",
                ..Image::default()
            },
        );
        exam.image(
            "IM2",
            Image {
                dose: "0.5",
                time,
                sop_instance: "1.1.2",
                instance_number: "2",
                ..Image::default()
            },
        );
        let result = exam.scan();
        // They could also be two copies of one shot. Nothing in the files tells, so the exam has to be named.
        let named = notes(&result).contains("15/01/2023");
        if (
            doses(&result.records[0]).len(),
            result.records[0].images_taken,
            named,
        ) != (2, 2, true)
        {
            wrong.push(format!(
                "AcquisitionTime {time:?}: {}, named in the notes: {named}",
                rows(&result)[0]
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn f09_two_reported_irradiations_are_not_merged() {
    // One report for each shot, no start time, but each names its own irradiation.
    let exam = Folder::new();
    for n in ["1", "2"] {
        let shot = vec![
            number(DAP, "2.1e-07", "Gy.m2"),
            event_uid(&format!("1.9.{n}")),
        ];
        exam.sr(
            &format!("SR{n}"),
            XRAY_DOSE_SR,
            STUDY,
            vec![container(EVENT, shot)],
        );
    }
    let result = exam.scan();
    assert_eq!(doses(&result.records[0]).len(), 2, "{}", rows(&result)[0]);
}
// <<< F-09

// >>> F-10
#[test]
fn f10_two_pictures_of_one_shot_are_listed_once() {
    let one = Image {
        dose: "2",
        time: "101500",
        sop_instance: "1.1.1",
        ..Image::default()
    };
    let two = Image {
        sop_instance: "1.1.2",
        ..one
    };
    let mut wrong = Vec::new();
    for (what, a, b) in [
        (
            "only one names the irradiation",
            Image {
                event: "1.9.1",
                ..one
            },
            two,
        ),
        (
            "time 101500 and 101500.000",
            one,
            Image {
                time: "101500.000",
                ..two
            },
        ),
        (
            "one irradiation, 0.821 and 0.82",
            Image {
                event: "1.9.1",
                dose: "0.821",
                ..one
            },
            Image {
                event: "1.9.1",
                dose: "0.82",
                ..two
            },
        ),
        (
            "one file twice, once without its time",
            one,
            Image { time: "", ..one },
        ),
    ] {
        let exam = Folder::new();
        exam.image("IM1", a).image("IM2", b);
        let result = exam.scan();
        if doses(&result.records[0]).len() != 1 {
            wrong.push(format!("{what}: {}", rows(&result)[0]));
        }
    }
    // Many devices write the moment in AcquisitionDateTime (0008,002A) only.
    let exam = Folder::new();
    for (name, picture) in [("IM1", one), ("IM2", two)] {
        exam.image(
            name,
            Image {
                time: "",
                ..picture
            },
        );
        exam.edit(name, |o| {
            o.put(words(Tag(0x0008, 0x002A), VR::DT, "20230115101500.000"));
        });
    }
    let result = exam.scan();
    if doses(&result.records[0]).len() != 1 {
        wrong.push(format!("only AcquisitionDateTime: {}", rows(&result)[0]));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn f10_one_exposure_in_two_reports_is_listed_once() {
    let first = Report {
        protocol: "HAND PA",
        doses: &[("1.5e-05", "101500")],
        ..Report::default()
    };
    let mut wrong = Vec::new();
    for (what, second) in [
        (
            "in Gy.m2 and in dGy.cm2",
            Report {
                unit: "dGy.cm2",
                doses: &[("1.50", "101500")],
                ..first
            },
        ),
        (
            "time with and without a fraction",
            Report {
                doses: &[("1.5e-05", "101500.000")],
                ..first
            },
        ),
        (
            "with 2 and with 3 digits",
            Report {
                doses: &[("1.52e-05", "101500")],
                ..first
            },
        ),
    ] {
        let exam = Folder::new();
        exam.report("SR1", first).report("SR2", second);
        let result = exam.scan();
        if doses(&result.records[0]).len() != 1 {
            wrong.push(format!("{what}: {}", rows(&result)[0]));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< F-10

// >>> F-11
#[test]
fn f11_each_image_is_read_in_its_own_devices_unit() {
    // The room writes dGy·cm², the portable unit Gy·m²; a report proves each.
    let (room, portable) = (["ACME", "ROOM", "R1", "1"], ["ACME", "PORTABLE", "P1", "2"]);
    let archive = Folder::new();
    for (study_uid, device, dose) in [("1.1", room, "1.5"), ("1.2", portable, "0.000015")] {
        archive.image(
            &format!("{study_uid}/IM"),
            Image {
                study_uid,
                device,
                dose,
                ..Image::default()
            },
        );
        archive.report(
            &format!("{study_uid}/SR"),
            Report {
                study_uid,
                doses: &[("1.5e-05", "")],
                ..Report::default()
            },
        );
    }
    // One exam with a picture from each: 2 dGy·cm² and 0.0025 Gy·m².
    let exam = Image {
        study_uid: "1.3",
        ..Image::default()
    };
    archive.image(
        "both/IM1",
        Image {
            device: room,
            dose: "2",
            time: "101500",
            ..exam
        },
    );
    archive.image(
        "both/IM2",
        Image {
            device: portable,
            dose: "0.0025",
            time: "101600",
            ..exam
        },
    );
    // As the workbook shows them.
    let sheet = workbook(&archive.scan(), Lang::En).remove(0).1;
    let doses = |row: &Vec<String>| {
        row.iter()
            .filter(|cell| cell.ends_with(" Gy.m2"))
            .cloned()
            .collect::<Vec<_>>()
    };
    let both = sheet
        .iter()
        .map(doses)
        .find(|doses| doses.len() == 2)
        .unwrap();
    assert_eq!(both, ["2.00e-05 Gy.m2", "2.50e-03 Gy.m2"]);
}
// <<< F-11

// >>> F-12
#[test]
fn f12_unnamed_devices_are_not_one_device() {
    let mut wrong = Vec::new();
    // No file says which device made it, or only who built it.
    for maker in ["", "FUJIFILM"] {
        let image = Image {
            device: [maker, "", "", ""],
            ..Image::default()
        };
        // The report of the first exam proves Gy·m². The second exam may come from the same device or from another.
        let archive = Folder::new();
        archive.image(
            "1/IM1",
            Image {
                study_uid: "1.1",
                dose: "0.000015",
                ..image
            },
        );
        archive.report(
            "1/SR",
            Report {
                study_uid: "1.1",
                doses: &[("1.5e-05", "")],
                ..Report::default()
            },
        );
        archive.image(
            "2/IM1",
            Image {
                study_uid: "1.2",
                dose: "0.005",
                date: "20230116",
                ..image
            },
        );
        let result = archive.scan();
        // The DICOM standard decides, and the user is told that the unit is not certain.
        let other = doses(&result.records[1]).join(", ");
        let told = other.contains("HIGHLIGHTED") || notes(&result).contains("16/01/2023");
        if !other.starts_with("5.00e-08") || !told {
            wrong.push(format!(
                "maker {maker:?}, second exam: {other}, {:?}, told: {told}",
                result.records[1].auto_basis
            ));
        }

        // Already right, and must stay so: not one of these values is possible in dGy·cm², so all are Gy·m².
        let archive = Folder::new();
        for (study_uid, dose) in [("1.1", "0.000015"), ("1.2", "0.00002"), ("1.3", "0.000008")] {
            archive.image(
                study_uid,
                Image {
                    study_uid,
                    dose,
                    ..image
                },
            );
        }
        let mut found: Vec<String> = archive.scan().records.iter().flat_map(doses).collect();
        found.sort();
        if found != ["1.50e-05", "2.00e-05", "8.00e-06"] {
            wrong.push(format!(
                "maker {maker:?}, three exams with small values: {found:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< F-12

// >>> F-13
#[test]
fn f13_a_device_with_two_proven_units_is_pointed_out() {
    // Until March the device wrote Gy·m², from April dGy·cm²: its reports show both.
    let device = ["ACME", "ROOM", "R1", "1"];
    let archive = Folder::new();
    for (study_uid, date, dose, report) in [
        ("1.1", "20240101", "0.000015", "1.5e-05"),
        ("1.2", "20240301", "0.0015", ""),
        ("1.3", "20240401", "1.5", "1.5e-05"),
    ] {
        archive.image(
            &format!("{study_uid}/IM"),
            Image {
                study_uid,
                date,
                dose,
                device,
                ..Image::default()
            },
        );
        if !report.is_empty() {
            archive.report(
                &format!("{study_uid}/SR"),
                Report {
                    study_uid,
                    date,
                    doses: &[(report, "")],
                    ..Report::default()
                },
            );
        }
    }
    let result = archive.scan();
    let march = &doses(&result.records[1])[0];
    let right = march.starts_with("1.50e-03");
    let flagged = march.contains("HIGHLIGHTED") || notes(&result).contains("01/03/2024");
    assert!(
        right || flagged,
        "true value 1.50e-03, shown {march}, and nothing says it is doubtful"
    );
}
// <<< F-13

// >>> F-14
#[test]
fn f14_an_impossible_report_value_is_highlighted() {
    // A report that writes dGy·cm² numbers under the unit Gy.m2: 1.5 Gy·m² is 15,000 Gy·cm².
    let exam = Folder::new();
    exam.report(
        "SR",
        Report {
            protocol: "CHEST PA",
            doses: &[("1.5", "101500")],
            ..Report::default()
        },
    );
    assert_eq!(
        doses(&exam.scan().records[0]),
        ["1.50e+00 (report) HIGHLIGHTED"]
    );
}
// <<< F-14

// >>> F-15
#[test]
fn f15_an_unreadable_image_dose_is_not_dropped_silently() {
    let mut silent = Vec::new();
    for dose in ["8,2", "1.5 dGy.cm2", "1.5\\2.0"] {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                dose,
                time: "101500",
                ..Image::default()
            },
        );
        exam.image(
            "IM2",
            Image {
                dose: "4",
                time: "101600",
                ..Image::default()
            },
        );
        let result = exam.scan();
        let named = notes(&result).contains("15/01/2023");
        if doses(&result.records[0]).len() != 2 && !named {
            silent.push(format!("{dose:?}: {}", rows(&result)[0]));
        }
    }
    assert!(
        silent.is_empty(),
        "values lost, and the notes do not name the exam: {silent:#?}"
    );
}
// <<< F-15

// >>> F-16
#[test]
fn f16_a_dose_report_is_not_dropped_silently() {
    let mut silent = Vec::new();
    for (concept, study_uid) in [
        ("DAP", STUDY),
        ("Dose-Area Product", STUDY),
        ("Kerma Area Product", STUDY),
        ("Prodotto dose area", STUDY),
        ("Dose Area Product", ""), // A good report that lost its StudyInstanceUID.
    ] {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                dose: "1.5",
                time: "101500",
                ..Image::default()
            },
        );
        exam.sr(
            "SR",
            XRAY_DOSE_SR,
            study_uid,
            vec![
                container(
                    EVENT,
                    vec![
                        number(("", concept), "1.5e-05", "Gy.m2"),
                        started("20230115101500"),
                    ],
                ),
                container(
                    EVENT,
                    vec![
                        number(("", concept), "2.0e-05", "Gy.m2"),
                        started("20230115101600"),
                    ],
                ),
            ],
        );
        let result = exam.scan();
        let read: usize = result.records.iter().map(|r| doses(r).len()).sum();
        if read < 2 && result.report.unread_reports == 0 {
            let said = warnings(&result);
            silent.push(format!(
                "{concept:?}, study UID {study_uid:?}: {}; warnings {said:?}",
                rows(&result)[0]
            ));
        }
    }
    assert!(silent.is_empty(), "{silent:#?}");
}

#[test]
fn f16_a_dose_rate_is_not_a_dose() {
    // Today the name is enough. If the unit becomes enough, too, this matters even more.
    let exam = Folder::new();
    let rate = number(("", "Dose Area Product Rate"), "3", "uGy.m2/s");
    exam.sr(
        "SR",
        XRAY_DOSE_SR,
        STUDY,
        vec![container(
            EVENT,
            vec![rate, number(DAP, "2.1e-07", "Gy.m2")],
        )],
    );
    let result = exam.scan();
    assert_eq!(
        (doses(&result.records[0]), result.report.unread_reports),
        (vec!["2.10e-07 (report)".to_string()], 0)
    );
}
// <<< F-16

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

// >>> F-18
#[test]
fn f18_the_workbook_says_what_was_left_out() {
    let good = |study_uid: &'static str| Image {
        study_uid,
        ..Image::default()
    };
    let mut silent = Vec::new();
    // Each odd archive is compared with a clean one that exports as many exams.
    for (what, odd, clean) in [
        (
            "an exam without a date was not exported",
            Image {
                date: "",
                ..good("1.2")
            },
            vec!["1.1"],
        ),
        (
            "a file without a study UID was grouped by guesswork",
            good(""),
            vec!["1.1", "1.2"],
        ),
    ] {
        let (archive, reference) = (Folder::new(), Folder::new());
        archive.image("1/IM1", good("1.1")).image("2/IM1", odd);
        for uid in clean {
            reference.image(&format!("{uid}/IM1"), good(uid));
        }
        assert_ne!(
            warnings(&archive.scan()),
            "",
            "the console does say it: {what}"
        );
        if notes(&archive.scan()) == notes(&reference.scan()) {
            silent.push(what);
        }
    }
    assert!(silent.is_empty(), "nothing in the notes sheet: {silent:#?}");
}

#[test]
fn f18_an_exam_without_a_description_is_counted() {
    let archive = Folder::new();
    archive.image(
        "1/IM1",
        Image {
            study_uid: "1.1",
            ..Image::default()
        },
    );
    archive.image(
        "2/IM1",
        Image {
            study_uid: "1.2",
            description: "",
            ..Image::default()
        },
    );
    // Exams by month: the title, the heads, one row for each type, the totals.
    let sheets = [Lang::It, Lang::En].map(|lang| {
        workbook(&archive.scan(), lang)[1].1[2..5]
            .concat()
            .join(" ")
    });
    let right = [
        "RX (senza descrizione) 1 1 RX TORACE PA 1 1 TOTALE 2 2",
        "XR (no description) 1 1 XR CHEST PA 1 1 TOTAL 2 2",
    ];
    assert_eq!(sheets, right, "of two exams");
    assert!(warnings(&archive.scan()).contains("without a description: 1"));
    // They can be chosen like every other type.
    let target = archive.path("out.xlsx");
    let output = run_with(
        &archive.path(""),
        &target,
        &["--exam", "RX (senza descrizione)"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
// <<< F-18

// >>> F-19
#[test]
fn f19_no_patient_name_from_a_folder_or_file_reaches_the_workbook() {
    let archive = Folder::new();
    archive.image(
        "RX ROSSI MARIO 1950/IM1",
        Image {
            study_uid: "1.1",
            description: "",
            ..Image::default()
        },
    );
    archive.image(
        "b/RX BIANCHI ANNA 12345.dcm",
        Image {
            study_uid: "1.2",
            description: "",
            ..Image::default()
        },
    );
    archive.image(
        "ECO addome/IM1",
        Image {
            study_uid: "1.3",
            description: "",
            ..Image::default()
        },
    );
    let text = format!("{:?}", workbook(&archive.scan(), Lang::It));
    let leaked: Vec<&str> = ["ROSSI", "BIANCHI"]
        .into_iter()
        .filter(|name| text.contains(name))
        .collect();
    assert!(leaked.is_empty(), "in the workbook: {leaked:?}");
    assert!(
        !text.contains("\"RX ADDOME\""),
        "a folder of ultrasounds became a radiograph"
    );
}

#[test]
fn f19_a_folder_names_no_exam() {
    let disk = Folder::new();
    disk.image(
        "RX MANO/archive/RX PIEDE/IM1",
        Image {
            description: "",
            ..Image::default()
        },
    );
    let name = |chosen: &str| {
        let result =
            dicom_to_excel::scan::scan(&disk.path(chosen), &AtomicBool::new(false), &mut |_| {})
                .unwrap();
        result.records[0].exam_type.clone()
    };
    // Neither a folder above the chosen one nor one inside it.
    let names = ["RX MANO/archive/RX PIEDE", "RX MANO/archive"].map(name);
    assert_eq!(names, ["RX (senza descrizione)"; 2]);
}
// <<< F-19

// >>> F-20
#[test]
fn f20_one_exam_with_many_values_does_not_inflate_every_row() {
    let archive = Folder::new();
    for n in 0..500 {
        archive.image(
            &format!("{n}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                ..Image::default()
            },
        );
    }
    // One small report of 1,000 values.
    let times: Vec<String> = (0..1000)
        .map(|s| format!("{:02}{:02}{:02}", 8 + s / 3600, s / 60 % 60, s % 60))
        .collect();
    let values: Vec<(&str, &str)> = times
        .iter()
        .map(|time| ("1.5e-05", time.as_str()))
        .collect();
    archive.report(
        "SR",
        Report {
            study_uid: "1.8",
            protocol: "CHEST PA",
            doses: &values,
            ..Report::default()
        },
    );
    let target = archive.path("out.xlsx");
    assert!(run(&archive.path(""), &target).status.success());
    let mut book = zip::ZipArchive::new(std::fs::File::open(target).unwrap()).unwrap();
    let mut sheet = String::new();
    std::io::Read::read_to_string(
        &mut book.by_name("xl/worksheets/sheet1.xml").unwrap(),
        &mut sheet,
    )
    .unwrap();
    let cells = sheet.matches("<c ").count();
    assert!(cells < 50_000, "{cells} cells written for 1,500 values");
}
// <<< F-20

// >>> F-22
#[test]
fn f22_figures_in_words_are_read_whole_or_reported() {
    let mut wrong = Vec::new();
    for (words, expected) in [
        ("Dose Area Product: 1.5e-05 Gy.m2, 2.0e-05 Gy.m2", 2),
        (
            "Dose Area Product: 1.5e-05 Gy.m2 (frontal), 2.0e-05 Gy.m2 (lateral)",
            2,
        ),
        (
            "Cumulative Dose Area Product: 3.5e-05 Gy.m2. Dose Area Product: 1.5e-05 Gy.m2",
            1,
        ),
        // 1.234 or 1234 mGy.cm2? Nothing tells, so it must be reported as unreadable.
        ("Dose Area Product: 1,234 mGy.cm2", 0),
    ] {
        let exam = Folder::new();
        exam.sr(
            "SR",
            XRAY_DOSE_SR,
            STUDY,
            vec![text(("121106", "Comment"), words)],
        );
        let result = exam.scan();
        let read = result.records.first().map(doses).unwrap_or_default();
        let reported = result.report.unread_reports > 0;
        let fine = if expected == 0 {
            read.is_empty() && reported
        } else {
            read.len() == expected || reported
        };
        if !fine {
            wrong.push(format!(
                "{words:?} -> {read:?}, reported as unread: {reported}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< F-22

// >>> F-39
#[test]
fn f39_an_empty_image_file_is_counted() {
    let whole = Folder::new();
    whole.image("1.dcm", Image::default());
    let clean = notes(&whole.scan());
    let start = std::fs::read(whole.path("1.dcm")).unwrap()[..100].to_vec();
    let mut silent = Vec::new();
    for (name, bytes, reason) in [
        ("2.dcm", vec![], "copied to a full disk"),
        ("IM0002", vec![], "the same, with a name without extension"),
        ("2.dcm", start, "the copy ended after 100 bytes"),
        (
            "2.DCM",
            vec![0; 4096],
            "the room was reserved, but nothing was written",
        ),
    ] {
        let exam = Folder::new();
        exam.image("1.dcm", Image::default());
        std::fs::write(exam.path(name), &bytes).unwrap();
        let result = exam.scan();
        let (warned, noted) = (!warnings(&result).is_empty(), notes(&result) != clean);
        if !(warned && noted) {
            silent.push(format!(
                "{name}, {} bytes ({reason}): warning {warned}, note {noted}",
                bytes.len()
            ));
        }
    }
    // Files that are no images: no false alarm. macOS writes the hidden ones.
    let other = Folder::new();
    other.image("1.dcm", Image::default());
    for (name, text) in [
        ("notes 1.txt", "text"),
        (".DS_Store", "Bud1"),
        ("._1.dcm", "Mac OS X"),
        (".localized", ""),
    ] {
        std::fs::write(other.path(name), text).unwrap();
    }
    assert_eq!(warnings(&other.scan()), "");
    assert!(silent.is_empty(), "{silent:#?}");
}

/// Symbolic links are common on macOS and Linux when a disk is full.
#[cfg(unix)]
#[test]
fn f39_a_linked_folder_is_counted() {
    use std::os::unix::fs::symlink;
    let (exam, disk) = (Folder::new(), Folder::new());
    exam.image("10000/1.dcm", Image::default());
    let clean = notes(&exam.scan());
    disk.image(
        "1.dcm",
        Image {
            study_uid: "1.2.3",
            ..Image::default()
        },
    );
    symlink(disk.path(""), exam.path("20000")).unwrap(); // a folder on another disk
    symlink("/not/connected", exam.path("30000")).unwrap(); // a disk that is not there
    let result = exam.scan();
    let told = (!warnings(&result).is_empty(), notes(&result) != clean);
    assert!(
        result.records.len() == 2 || told == (true, true),
        "rows {}, warning and note: {told:?}",
        result.records.len()
    );
}
// <<< F-39

// >>> F-40
#[test]
fn f40_a_report_that_is_cut_short_is_always_mentioned() {
    let whole = Folder::new();
    whole.report(
        "SR",
        Report {
            doses: &[("1.5e-05", "20230115101500"), ("2e-05", "20230115101600")],
            ..Report::default()
        },
    );
    let bytes = std::fs::read(whole.path("SR")).unwrap();
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            time: "101500",
            ..Image::default()
        },
    );
    let mut silent = Vec::new();
    // Shorter files: see F-39.
    for length in 132..bytes.len() {
        std::fs::write(exam.path("SR"), &bytes[..length]).unwrap();
        let result = exam.scan();
        if result.records.len() == 1
            && doses(&result.records[0]).len() < 2
            && warnings(&result).is_empty()
        {
            silent.push(length);
        }
    }
    assert!(
        silent.is_empty(),
        "a dose is lost without a warning in {} of {} cut files, for example at {:?}",
        silent.len(),
        bytes.len() - 132,
        &silent[..8]
    );
}
// <<< F-40

// >>> F-41
/// How much text the program keeps to name an exam and to recognise its shots, in bytes.
fn kept(result: &ScanResult) -> usize {
    let record = &result.records[0];
    record.exam_type.len() + record.shots.iter().map(String::len).sum::<usize>()
}

#[test]
fn f41_a_long_start_time_is_not_copied_for_every_dose() {
    // One irradiation with 200 doses. Its start time goes on for 60,000 more digits.
    let mut content = vec![started(&format!("20230115{}", "1".repeat(60_000)))];
    content.extend((0..200).map(|n| number(DAP, &format!("1.{n:03}e-05"), "Gy.m2")));
    let exam = Folder::new();
    exam.sr("SR", XRAY_DOSE_SR, STUDY, vec![container(EVENT, content)]);
    let (size, result) = (exam.path("SR").metadata().unwrap().len(), exam.scan());
    assert_eq!(
        doses(&result.records[0]).len(),
        200,
        "the doses are read all the same"
    );
    assert!(
        kept(&result) < 100_000,
        "a file of {size} bytes, {} bytes kept",
        kept(&result)
    );
}

#[test]
fn f41_long_texts_of_an_image_are_not_kept() {
    // Fifty images of one exam. The first has a name and a maker of 60,000 letters.
    let long = "A".repeat(60_000);
    let exam = Folder::new();
    exam.image(
        "IM01",
        Image {
            description: &long,
            device: [&long, "", "", ""],
            time: "101501",
            ..Image::default()
        },
    );
    for n in 2..=50 {
        exam.image(
            &format!("IM{n:02}"),
            Image {
                time: &format!("1015{n:02}"),
                ..Image::default()
            },
        );
    }
    let result = exam.scan();
    // The picture whose description is nonsense has a row of its own: its projection is not known.
    let listed: usize = result.records.iter().map(|r| doses(r).len()).sum();
    assert_eq!(listed, 50, "the doses are read all the same");
    assert!(kept(&result) < 100_000, "{} bytes kept", kept(&result));
}
// <<< F-41

// >>> F-42
#[test]
fn f42_the_kind_of_processing_does_not_name_an_exam() {
    const PROCESSING: Tag = Tag(0x0018, 0x1400);
    const BODY_PART: Tag = Tag(0x0018, 0x0015);
    let mut wrong = Vec::new();
    for (processing, description, body_part, right) in [
        ("STYLE_M", "CHEST PA", "", "RX TORACE PA"),
        ("ERECT", "CHEST PA", "", "RX TORACE PA"),
        ("STANDARD", "CHEST PA", "", "RX TORACE PA"),
        ("STANDARD", "", "CHEST", "RX TORACE"),
        ("STYLE_M", "", "", "RX (senza descrizione)"),
        // Where it names a body part, it still is the best name there is.
        ("FOOT/FOOT AP/STYLE_M", "DX", "", "RX PIEDE AP"),
        // The name of an exam says more than the body part.
        ("STANDARD", "CLISMA OPACO", "ABDOMEN", "RX CLISMA OPACO"),
        ("MUSICA", "CLISMA OPACO", "", "RX CLISMA OPACO"),
    ] {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                description,
                ..Image::default()
            },
        );
        exam.edit("IM1", |object| {
            object.put(words(PROCESSING, VR::LO, processing));
            object.put(words(BODY_PART, VR::CS, body_part));
        });
        let found = exam.scan().records[0].exam_type.clone();
        if found != right {
            wrong.push(format!(
                "{processing}, {description}, {body_part} -> {found:?}, not {right:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< F-42

// >>> F-23
#[test]
fn f23_an_exam_with_a_missing_value_is_named() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "1.5",
            time: "101500",
            ..Image::default()
        },
    );
    exam.image(
        "IM2",
        Image {
            dose: "",
            time: "101600",
            ..Image::default()
        },
    );
    let result = exam.scan();
    let said = notes(&result).contains("15/01/2023");
    assert!(
        said,
        "{}: one dose is missing and the notes do not name the exam",
        rows(&result)[0]
    );
}
// <<< F-23

// >>> F-24
#[test]
fn f24_a_value_of_unknown_vr_is_read() {
    // What software that does not know a tag does with it: the text stays, the VR becomes UN.
    let unknown = |tag, value: &str| {
        DataElement::new(tag, VR::UN, PrimitiveValue::from(value.as_bytes().to_vec()))
    };
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "",
            date: "",
            ..Image::default()
        },
    );
    exam.edit("IM1", |o| {
        o.put(unknown(Tag(0x0018, 0x115E), "8.20"));
        o.put(unknown(Tag(0x0008, 0x0020), "20230115"));
    });
    assert_eq!(
        rows(&exam.scan()),
        ["15/01/2023 | RX TORACE PA | 16 - 60 | 8.20e-05 | images 1"]
    );
}
// <<< F-24

// >>> F-25
#[test]
fn f25_ages_in_days_and_weeks_count_as_years() {
    let mut wrong = Vec::new();
    for age in ["400D", "731D", "053W", "104W"] {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                age,
                ..Image::default()
            },
        );
        let group = exam.scan().records[0].age;
        if group != Some(AgeGroup::From1To16) {
            wrong.push(format!("{age} -> {group:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
// <<< F-25

// >>> F-26
#[test]
fn f26_an_impossible_date_makes_no_impossible_month() {
    let archive = Folder::new();
    for (n, date) in ["20241399", "00000000", "240115", "15/01/2024"]
        .iter()
        .enumerate()
    {
        archive.image(
            &format!("{n}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                date,
                ..Image::default()
            },
        );
    }
    let book = workbook(&archive.scan(), Lang::En);
    let months = &book[1].1[1];
    let odd: Vec<&String> = months
        .iter()
        .filter(|m| m.contains('/') && *m != "??/????")
        .collect();
    assert!(odd.is_empty(), "months in the summary: {odd:?}");
}

#[test]
fn f26_an_impossible_date_belongs_to_no_year_and_no_range() {
    use dicom_to_excel::summary::{DateRange, limit_dates, parse_bound, years};
    let archive = Folder::new();
    for (n, date) in ["20240115", "20241399", "00000000", "240115", "15/01/2024"]
        .iter()
        .enumerate()
    {
        archive.image(
            &format!("{n}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                date,
                ..Image::default()
            },
        );
    }
    let records = archive.scan().records;
    let years: Vec<String> = years(&records).into_iter().map(|(year, _)| year).collect();
    let mut kept: Vec<_> = records.iter().collect();
    let undated = limit_dates(
        &mut kept,
        &DateRange {
            from: parse_bound("2024-01"),
            to: None,
        },
    );
    let kept: Vec<&str> = kept.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(
        (years, kept, undated),
        (vec!["2024".into(), "????".into()], vec!["15/01/2024"], 4)
    );
}
// <<< F-26

// >>> F-27
#[test]
fn f27_an_overwrite_answer_applies_to_the_exams_it_was_asked_for() {
    use dicom_to_excel::cli::GuiOverrides;
    use dicom_to_excel::gui::App;
    use eframe::egui;
    use egui_kittest::{Harness, kittest::Queryable};

    #[derive(Debug)]
    struct Dropped(std::path::PathBuf);
    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            Err("a folder".into())
        }
    }
    fn settle(window: &mut Harness<'static, App>) {
        window.step();
        while window.state().busy() {
            std::thread::sleep(std::time::Duration::from_millis(2));
            window.step();
        }
        window.run_steps(2);
    }

    let archive = Folder::new();
    archive.image(
        "a/IM1",
        Image {
            study_uid: "1.1",
            description: "CHEST PA",
            ..Image::default()
        },
    );
    archive.image(
        "b/IM1",
        Image {
            study_uid: "1.2",
            description: "KNEE LAT",
            ..Image::default()
        },
    );
    let target = archive.path("out.xlsx");
    std::fs::write(&target, "older").unwrap();
    let folder = Some(archive.path("a"));
    let mut window: Harness<'static, App> = Harness::builder()
        .with_size(egui::vec2(1040.0, 1700.0))
        .build_eframe(move |cc| {
            App::new(
                cc,
                GuiOverrides {
                    ui_lang: Some(Lang::En),
                    excel_lang: Some(Lang::En),
                    folder,
                    ..GuiOverrides::default()
                },
            )
        });
    settle(&mut window);
    window.state_mut().set_output_file(target.clone());
    settle(&mut window);
    window.get_by_label("Export Excel").click();
    settle(&mut window);
    assert!(
        window.query_by_label("Overwrite").is_some(),
        "the question is open"
    );
    // While it is open, another folder is dropped on the window.
    window
        .input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(archive.path("b"))));
    settle(&mut window);
    if window.query_by_label("Overwrite").is_some() {
        window.get_by_label("Overwrite").click();
        settle(&mut window);
    }
    let bytes = std::fs::read(&target).unwrap();
    if bytes != b"older" {
        let exported = read_back(bytes)[0].1[2][1].clone();
        assert_eq!(
            exported, "XR CHEST PA",
            "the file agreed to for folder a holds the exams of folder b"
        );
    }
}
// <<< F-27

// >>> F-28
#[test]
fn f28_matching_a_report_to_images_is_not_quadratic() {
    // The same 1,001 files twice. In the second folder the report belongs to another exam,
    // so there is nothing to match.
    let archive = |report_study: &str| {
        let folder = Folder::new();
        for i in 0..1000 {
            folder.image(
                &format!("IM{i:05}"),
                Image {
                    dose: "1.000",
                    sop_instance: &format!("1.1.{i}"),
                    ..Image::default()
                },
            );
        }
        // 3 % away from every image: near enough to be compared digit by digit, never the same.
        folder.report(
            "SR",
            Report {
                study_uid: report_study,
                doses: &vec![("1.03e-05", ""); 1000],
                ..Report::default()
            },
        );
        folder
    };
    let folders = [archive(STUDY), archive("1.9")];
    // The shortest of three scans each, in turns: other work on the machine can only add time.
    let mut best = [f64::MAX; 2];
    for _ in 0..3 {
        for (folder, best) in folders.iter().zip(&mut best) {
            let start = Instant::now();
            folder.scan();
            *best = best.min(start.elapsed().as_secs_f64());
        }
    }
    let [matched, unmatched] = best;
    assert!(
        matched < 2.0 * unmatched,
        "{matched:.2} s with matching, {unmatched:.2} s without"
    );

    // Already right, and must stay so: a smaller exam is quick, too, even if everything happens in one second and
    // nothing agrees. The sums of F-08 make this slow if they start anew for each pair.
    let exam = Folder::new();
    for i in 0..400 {
        exam.image(
            &format!("IM{i}"),
            Image {
                dose: &(50 + i).to_string(),
                time: "101500",
                sop_instance: &format!("1.1.{i}"),
                ..Image::default()
            },
        );
    }
    let values: Vec<String> = (0..400).map(|i| format!("1.{i:03}e-08")).collect();
    let lines: Vec<_> = values
        .iter()
        .map(|value| (value.as_str(), "101500"))
        .collect();
    exam.report(
        "SR",
        Report {
            doses: &lines,
            ..Report::default()
        },
    );
    let start = Instant::now();
    exam.scan();
    assert!(
        start.elapsed().as_secs() < 30,
        "400 images and 400 report values: {:.0} s",
        start.elapsed().as_secs_f64()
    );
}
// <<< F-28

// >>> F-29
#[test]
fn f29_a_long_exam_name_does_not_stop_the_program() {
    // Longer than a DICOM name may be (64 characters), but the file is readable.
    let archive = Folder::new();
    archive.image(
        "in/IM1",
        Image {
            description: &"A".repeat(65_532),
            ..Image::default()
        },
    );
    let output = run(&archive.path("in"), &archive.path("out.xlsx"));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{}: {}",
        output.status,
        said.trim()
    );
}

#[test]
fn f29_an_exam_name_of_many_emoji_does_not_block_the_export() {
    let archive = Folder::new();
    archive.image("IM1", Image::default());
    let mut result = archive.scan();
    // 32,769 UTF-16 units: under the limit in characters, over it as Excel counts.
    result.records[0].exam_type = format!("RX {}", "\u{1F600}".repeat(16_383));
    let built = std::panic::catch_unwind(|| workbook(&result, Lang::It));
    assert!(
        built.is_ok(),
        "no workbook can be made of the whole archive"
    );
}

#[test]
fn f29_many_exam_names_do_not_block_the_daily_workbook() {
    use dicom_to_excel::scan::StudyRecord;
    let archive = Folder::new();
    archive.image("IM1", Image::default());
    let mut result = archive.scan();
    let one = result.records[0].clone();
    // The daily sheet has a column for each exam name, and a sheet has 16,384 columns.
    result.records = (0..17_000)
        .map(|n| StudyRecord {
            exam_type: format!("RX {n}"),
            ..one.clone()
        })
        .collect();
    let built = std::panic::catch_unwind(|| workbook(&result, Lang::It));
    assert!(
        built.is_ok(),
        "no workbook can be made of the whole archive"
    );
}
// <<< F-29

// >>> F-30
#[test]
fn f30_the_output_never_replaces_a_dicom_file() {
    // A file without preamble, which the program itself reads as DICOM.
    let archive = Folder::new();
    common::write_bare(
        &archive.path("in/IM1"),
        &Image {
            sop_instance: "1.1.1",
            ..Image::default()
        },
    );
    let precious = archive.path("in/IM1");
    let before = std::fs::read(&precious).unwrap();
    let output = run(&archive.path("in"), &precious);
    let same = std::fs::read(&precious).unwrap() == before;
    assert!(
        same,
        "{}: the only copy of the image is now a workbook",
        output.status
    );
}
// <<< F-30

// >>> F-31
#[test]
fn f31_one_exam_under_two_spellings_is_one_type() {
    let archive = Folder::new();
    for (n, description) in ["CHEST PA", "XR CHEST PA", "X-RAY CHEST PA", "RX TORACE PA"]
        .iter()
        .enumerate()
    {
        archive.image(
            &format!("{n}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                description,
                ..Image::default()
            },
        );
    }
    let result = archive.scan();
    let types: BTreeSet<&str> = result
        .records
        .iter()
        .map(|r| r.exam_type.as_str())
        .collect();
    assert_eq!(types.len(), 1, "{types:?}");
}
// <<< F-31

// >>> F-43
#[test]
fn f43_without_an_age_the_date_of_birth_gives_the_age_group() {
    let mut wrong = Vec::new();
    // All exams are of 15/01/2023.
    for (birth, age, right) in [
        ("20220116", "", Some(AgeGroup::Under1)),
        ("20220115", "", Some(AgeGroup::From1To16)),
        ("19620116", "", Some(AgeGroup::From17To60)),
        ("19620115", "", Some(AgeGroup::Over60)),
        // The age that the device wrote counts first.
        ("20220116", "070Y", Some(AgeGroup::Over60)),
        // This stands for an unknown date. Nobody is 123 years old.
        ("19000101", "", None),
    ] {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                age,
                ..Image::default()
            },
        );
        exam.edit("IM1", |object| {
            object.put(words(Tag(0x0010, 0x0030), VR::DA, birth));
        });
        let result = exam.scan();
        if result.records[0].age != right {
            wrong.push(format!(
                "born {birth}, age {age:?} -> {:?}",
                result.records[0].age
            ));
        }
        // Only the group is for others to see.
        let debug = run_with(&exam.path(""), &exam.path("out.xlsx"), &["--debug"]);
        let shown = format!(
            "{:?}{}{:?}",
            workbook(&result, Lang::En),
            warnings(&result),
            debug
        );
        assert!(!shown.contains(birth), "the date of birth is shown");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< F-43

// >>> F-32
#[test]
fn f32_a_date_cannot_control_the_terminal() {
    let archive = Folder::new();
    archive.image(
        "in/IM1",
        Image {
            date: "\u{1b}[2J",
            ..Image::default()
        },
    ); // "Clear the screen".
    let output = Command::new(env!("CARGO_BIN_EXE_dicom_to_excel"))
        .args([
            archive.path("in").as_os_str(),
            "-o".as_ref(),
            archive.path("out.xlsx").as_os_str(),
        ])
        .args(["--ui-lang", "en", "--year", "1999"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    let raw: Vec<&str> = said
        .lines()
        .filter(|line| line.contains('\u{1b}'))
        .collect();
    assert!(raw.is_empty(), "sent to the terminal as is: {raw:?}");
}
// <<< F-32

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

// >>> F-38
#[test]
fn f38_cancel_works_until_the_scan_ends() {
    let archive = Folder::new();
    archive.image("IM1", Image::default());
    let cancel = AtomicBool::new(false);
    // Cancel is pressed when the last file has been read; matching comes after it.
    let result = dicom_to_excel::scan::scan(&archive.path(""), &cancel, &mut |progress| {
        cancel.store(progress.done == progress.total, Ordering::Relaxed);
    });
    assert!(result.is_err(), "the scan went on and returned a result");
}
// <<< F-38

// >>> DR-1
#[test]
fn dr1_one_large_exposure_does_not_change_the_unit_of_a_device() {
    // A device that writes Gy·m² and has no reports: five radiographs and one of 12 Gy·cm².
    let device = ["FUJIFILM", "CALNEO", "R1", "1"];
    let archive = Folder::new();
    for (n, dose) in [
        "0.00001", "0.00002", "0.000015", "0.00012", "0.00008", "0.0012",
    ]
    .iter()
    .enumerate()
    {
        archive.image(
            &format!("{n}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                dose,
                device,
                ..Image::default()
            },
        );
    }
    let shown: Vec<String> = archive.scan().records.iter().flat_map(doses).collect();
    assert_eq!(
        shown,
        [
            "1.00e-05", "2.00e-05", "1.50e-05", "1.20e-04", "8.00e-05", "1.20e-03"
        ]
    );
}
// <<< DR-1

// >>> DR-2
#[test]
fn dr2_a_year_that_is_not_there_stops_the_export() {
    let archive = Folder::new();
    archive.image(
        "in/IM1",
        Image {
            date: "20240105",
            ..Image::default()
        },
    );
    let mut wrong = Vec::new();
    // If at least one of the years is there, nothing changes: a warning, and an export of that year.
    for (years, code, exported) in [
        ("2019", 2, false),
        ("abc", 2, false),
        ("", 2, false),
        ("2019,2024", 0, true),
    ] {
        let target = archive.path(&format!("{years}.xlsx"));
        let output = run_with(&archive.path("in"), &target, &["--year", years]);
        if (output.status.code(), target.exists()) != (Some(code), exported) {
            wrong.push(format!(
                "--year {years:?}: {}, workbook written: {}",
                output.status,
                target.exists()
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
// <<< DR-2

// >>> DR-3
#[test]
fn dr3_a_run_without_a_workbook_is_no_success() {
    let archive = Folder::new();
    archive.image(
        "in/IM1",
        Image {
            date: "20230115",
            ..Image::default()
        },
    );
    std::fs::create_dir(archive.path("empty")).unwrap();
    let mut wrong = Vec::new();
    for (what, source, options) in [
        ("an empty folder", "empty", &[][..]),
        ("dates that leave nothing", "in", &["--from", "2024-01"]),
        (
            "a year and dates that leave nothing",
            "in",
            &["--year", "2023", "--to", "2022-12"],
        ),
    ] {
        let target = archive.path("out.xlsx");
        let output = run_with(&archive.path(source), &target, options);
        if output.status.code() != Some(1) || target.exists() {
            wrong.push(format!(
                "{what}: {}, workbook written: {}",
                output.status,
                target.exists()
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[cfg(target_os = "linux")]
#[test]
fn dr3_a_workbook_under_another_name_has_an_exit_code_of_its_own() {
    use std::os::unix::{fs::PermissionsExt, process::CommandExt};
    let archive = Folder::new();
    archive.image("in/IM1", Image::default());
    // Last month's file, locked. Being read-only stops ordinary users. Being a program that runs stops root as well.
    let target = archive.path("out.xlsx");
    assert!(
        Command::new("cp")
            .arg("/bin/sleep")
            .arg(&target)
            .status()
            .unwrap()
            .success()
    );
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o555)).unwrap();
    let old = std::fs::read(&target).unwrap();
    let mut running = Command::new(&target)
        .arg0("sleep")
        .arg("60")
        .spawn()
        .expect("start a program in the temporary folder");
    let output = run(&archive.path("in"), &target);
    running.kill().unwrap();
    running.wait().unwrap();
    assert!(
        std::fs::read(&target).unwrap() == old,
        "the locked file was changed"
    );
    // The exams are in a file with another name, and the console says which.
    let names = std::fs::read_dir(archive.path(""))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let others: Vec<String> = names.filter(|name| name.starts_with("out_")).collect();
    let [other] = &others[..] else {
        panic!("one new workbook expected, not {others:?}")
    };
    let (_, rows) = &read_back(std::fs::read(archive.path(other)).unwrap())[0];
    assert!(
        rows.iter()
            .any(|row| row.iter().any(|cell| cell == "15/01/2023")),
        "the exam is missing: {rows:?}"
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(other),
        "the console does not name the new file"
    );
    assert_eq!(
        output.status.code(),
        Some(3),
        "the file that was asked for still has its old content"
    );
}
// <<< DR-3

// >>> DR-4
#[test]
fn dr4_what_counts_as_an_x_ray_exam() {
    // One exam a day, the first on the 10th. The last file is crafted: its modality clears the screen.
    let archive = Folder::new();
    for (n, modality) in ["DX", "RG", "DF", "", "OP", "CT", "\u{1b}[2JX"]
        .iter()
        .enumerate()
    {
        let (study_uid, date) = (&format!("1.7.{n}"), &format!("202301{}", 10 + n));
        archive.image(
            &format!("in/IM{n}"),
            Image {
                study_uid,
                date,
                modality,
                ..Image::default()
            },
        );
    }
    let result =
        dicom_to_excel::scan::scan(&archive.path("in"), &AtomicBool::new(false), &mut |_| {})
            .unwrap();
    let days: Vec<&str> = result.records.iter().map(|r| &r.date[..2]).collect();
    assert_eq!(
        days,
        ["10", "11", "12", "13"],
        "DX, RG, DF and no modality are X-ray exams, OP and CT are not"
    );
    // The program says what it skipped, not only how much.
    let output = run(&archive.path("in"), &archive.path("out.xlsx"));
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    let words: Vec<&str> = said.split(|c: char| !c.is_alphanumeric()).collect();
    assert!(words.contains(&"OP") && words.contains(&"CT"), "{said}");
    assert!(!said.contains('\u{1b}'), "{said:?}");
}
// <<< DR-4

// >>> DR-5
#[test]
fn dr5_doses_are_numbers() {
    use calamine::{Data, Reader, Xlsx, open_workbook};
    // The first exam has three values, the second has one.
    let archive = Folder::new();
    let doses = [
        ("1.7.1", "1.23456"),
        ("1.7.1", "0.25"),
        ("1.7.1", "nan"),
        ("1.7.2", "3"),
    ];
    for (n, (study_uid, dose)) in doses.into_iter().enumerate() {
        let (name, time, date) = (
            &format!("IM{n}"),
            &format!("10150{n}"),
            &format!("2023011{}", &study_uid[4..]),
        );
        archive.image(
            &format!("in/{name}"),
            Image {
                study_uid,
                date,
                time,
                dose,
                sop_instance: name,
                ..Image::default()
            },
        );
    }
    let target = archive.path("out.xlsx");
    assert!(run(&archive.path("in"), &target).status.success());
    let mut book: Xlsx<_> = open_workbook(&target).unwrap();
    let sheet = book.worksheet_range_at(0).unwrap().unwrap();
    let rows: Vec<&[Data]> = sheet.rows().skip(2).map(|row| &row[6..]).collect();
    // What SUM gives in Excel. The cells hold the full values, not the three digits that they show.
    let sum = rows[0].iter().fold(0.0, |sum, cell| {
        if let Data::Float(dose) = cell {
            sum + dose
        } else {
            sum
        }
    });
    assert!(
        (sum - 1.48456e-5).abs() < 1e-12,
        "the sum of the doses is {sum:e}: {:?}",
        rows[0]
    );
    // A value that is no number stays visible as text. A cell without a dose stays empty: 0 would be a dose.
    assert_eq!(rows[0][2], Data::String("nan Gy.m2".into()));
    assert_eq!(rows[1][1..], [Data::Empty, Data::Empty]);
    // The cells still show the unit: it is in their number format.
    let mut book = zip::ZipArchive::new(std::fs::File::open(&target).unwrap()).unwrap();
    let mut styles = String::new();
    std::io::Read::read_to_string(&mut book.by_name("xl/styles.xml").unwrap(), &mut styles)
        .unwrap();
    assert!(styles.contains("Gy.m2"), "the doses do not show their unit");
}

#[test]
fn dr5_dates_are_dates() {
    use calamine::{Data, Reader, Xlsx, open_workbook};
    let archive = Folder::new();
    // The last three are no dates, or none that Excel can hold. They must not vanish.
    for (n, date) in ["20230115", "2024.02.10", "20230230", "18991231", "UNKNOWN"]
        .iter()
        .enumerate()
    {
        archive.image(
            &format!("in/{n}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                date,
                ..Image::default()
            },
        );
    }
    let target = archive.path("out.xlsx");
    let output = run(&archive.path("in"), &target);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut book: Xlsx<_> = open_workbook(&target).unwrap();
    let sheet = book.sheet_names()[0].clone();
    let range = book.worksheet_range(&sheet).unwrap();
    let mut shown: Vec<String> = range
        .rows()
        .skip(2)
        .map(|row| match &row[0] {
            Data::DateTime(day) => format!("date {:?}", day.to_ymd_hms_milli()),
            other => format!("text {other}"),
        })
        .collect();
    shown.sort();
    let right = [
        "date (2023, 1, 15, 0, 0, 0, 0)",
        "date (2024, 2, 10, 0, 0, 0, 0)",
        "text 30/02/2023",
        "text 31/12/1899",
        "text UNKNOWN",
    ];
    assert_eq!(shown, right);
}
// <<< DR-5

// >>> DR-10
#[test]
fn dr10_one_kind_of_exam_has_one_name() {
    let cases: [(&str, &[&str]); 16] = [
        (
            "RX TORACE LL",
            &[
                "CHEST LAT",
                "CHEST LATERAL",
                "THORAX LAT",
                "TORACE LATERALE",
                "CHEST L LAT",
                "CHEST_LAT",
                "RXTORACE L.L.",
                "CHEST RL",
            ],
        ),
        (
            "RX MANO SX AP",
            &[
                "LEFT HAND AP",
                "HAND L AP",
                "MANO SX AP",
                "MANO SINISTRA AP",
                "HAND_LEFT_AP",
                "HAND, LEFT, AP",
            ],
        ),
        (
            "RX GINOCCHIO DX/SX AP",
            &[
                "KNEES AP",
                "BOTH KNEES AP",
                "KNEE BILATERAL AP",
                "GINOCCHIA AP",
                "KNEE RIGHT/KNEE LEFT AP",
            ],
        ),
        (
            "RX COLONNA CERVICALE AP",
            &[
                "CERVICAL SPINE AP",
                "C-SPINE AP",
                "CSPINE AP",
                "XR SPINE CERVICAL AP",
                "RACHIDE CERVICALE AP",
            ],
        ),
        (
            "RX COLONNA LOMBOSACRALE",
            &[
                "LUMBOSACRAL SPINE",
                "LS SPINE",
                "COLONNA_L/S",
                "RACHIDE LOMBO-SACRALE",
            ],
        ),
        (
            "RX COLONNA DORSOLOMBARE",
            &[
                "THORACOLUMBAR SPINE",
                "COLONNA DORSO-LOMBARE",
                "RACHIDE DORSOLOMBARE",
            ],
        ),
        (
            "RX TIBIA + PERONE AP",
            &[
                "TIB/FIB AP",
                "TIBIA FIBULA AP",
                "FIBULA + TIBIA AP",
                "TIBIA E PERONE AP",
            ],
        ),
        (
            "RX TESTA FEMORE",
            &["FEMUR HEAD", "FEMORAL HEAD", "TESTA DEL FEMORE"],
        ),
        // The maintainer has confirmed these names, and those of CHEST RL and THORACOLUMBAR SPINE.
        ("RX TORACE", &["CHEST WALL"]),
        ("RX COLLO PIEDE", &["COLLO DEL PIEDE", "INSTEP"]),
        ("RX COSTOLE", &["COSTOLA", "COSTOLE", "RIB", "RIBS"]),
        ("RX DITO", &["DITA", "DITO", "FINGERS", "FINGER"]),
        (
            "RX DITO PIEDE",
            &["DITA PIEDE", "DITO PIEDE", "TOES", "TOE"],
        ),
        (
            "RX COLONNA DORSALE",
            &["COLONNA TORACICA", "DORSAL SPINE", "THORACIC SPINE"],
        ),
        ("RX ROTULA AX", &["PATELLA SKYLINE", "PATELLA AX"]),
        ("RX MANO DX", &["DX HAND", "HAND RIGHT", "MANO DX"]),
    ];
    let mut wrong = Vec::new();
    for (right, spellings) in cases {
        for spelling in spellings {
            let found = named(&[spelling]);
            if found != right {
                wrong.push(format!("{spelling} -> {found}, not {right}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn dr10_words_that_look_alike_stay_apart() {
    let cases = [
        ("L SPINE LAT", "RX COLONNA LOMBARE LL"),
        ("TORACE IN PIEDI", "RX TORACE"),
        ("DITA DEI PIEDI", "RX DITO PIEDE DX/SX"),
        ("PIEDE SX V DITO", "RX DITO PIEDE SX"),
        ("COLLO DEL PIEDE DX", "RX COLLO PIEDE DX"),
        ("NECK OF FEMUR RIGHT", "RX COLLO FEMORE DX"),
        ("COLLO E FEMORE DX", "RX COLLO + FEMORE DX"),
        ("RADIUS HEAD", "RX CAPITELLO RADIALE"),
        ("C-ARM ERCP", "RX ERCP"),
        ("DX HAND LEFT", "RX MANO SX"),
        ("BACINO E ANCA DX", "RX BACINO + ANCA DX"),
        // What nobody can know stays as it is.
        ("FIBULAR HEAD SX", "RX FIBULAR HEAD SX"),
        ("COLLO OMERO SX", "RX OMERO COLLO SX"),
        ("MANO DORSALE", "RX MANO DORSALE"),
        ("GOMITO DX L", "RX GOMITO L DX"),
        ("THORACIC OUTLET", "RX THORACIC OUTLET"),
    ];
    let found = cases.map(|(description, _)| named(&[description]));
    assert_eq!(found, cases.map(|(_, right)| right));
}

#[test]
fn dr10_both_languages_have_the_same_types() {
    let archive = Folder::new();
    let descriptions = [
        "CHEST LAT",
        "TORACE LL",
        "HANDS",
        "RX MANI",
        "C-SPINE",
        "COLONNA CERVICALE",
        "CLISMA OPACO",
        "",
    ];
    for (n, description) in descriptions.iter().enumerate() {
        archive.image(
            &format!("{n}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                description,
                ..Image::default()
            },
        );
    }
    let [italian, english] = [Lang::It, Lang::En].map(|lang| {
        let mut rows = workbook(&archive.scan(), lang)[1].1[2..].to_vec();
        rows.truncate(5);
        rows.sort();
        rows.into_iter()
            .map(|row| format!("{} {}", row[0], row[1]))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        italian,
        [
            "RX (senza descrizione) 1",
            "RX CLISMA OPACO 1",
            "RX COLONNA CERVICALE 2",
            "RX MANO DX/SX 2",
            "RX TORACE LL 2"
        ]
    );
    assert_eq!(
        english,
        [
            "XR (no description) 1",
            "XR CERVICAL SPINE 2",
            "XR CHEST LAT 2",
            "XR CLISMA OPACO 1",
            "XR HAND RIGHT/LEFT 2"
        ]
    );
}
// <<< DR-10

// >>> DR-12
#[test]
fn dr12_deleted_exams_are_not_counted() {
    let disk = Folder::new();
    disk.image(
        "archive/IM1",
        Image {
            study_uid: "1.1",
            ..Image::default()
        },
    );
    for (n, folder) in [
        ".Trashes/501",
        ".Trash-1000/files/exam",
        "archive/$RECYCLE.BIN/S-1-5-21",
    ]
    .iter()
    .enumerate()
    {
        disk.image(
            &format!("{folder}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                ..Image::default()
            },
        );
    }
    let result = disk.scan();
    assert_eq!(
        result.records.len(),
        1,
        "exams, of which three are in the trash"
    );
    let said = warnings(&result);
    assert!(
        said.contains(": 3."),
        "how many files were left out: {said:?}"
    );
    // Someone who opens the trash wants to see what is in it.
    let opened =
        dicom_to_excel::scan::scan(&disk.path(".Trashes"), &AtomicBool::new(false), &mut |_| {})
            .unwrap();
    assert_eq!(opened.records.len(), 1, "exams in the trash folder itself");
}
// <<< DR-12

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

#[test]
fn f10_of_two_copies_the_more_precise_value_is_kept() {
    let exam = Folder::new();
    let copy = Image {
        event: "1.9.1",
        time: "101500",
        ..Image::default()
    };
    for (name, dose, sop_instance) in [("IM1", "0.82", "1.1.1"), ("IM2", "0.821", "1.1.2")] {
        exam.image(
            name,
            Image {
                dose,
                sop_instance,
                ..copy
            },
        );
    }
    assert_eq!(doses(&exam.scan().records[0]), ["8.21e-06"]);
}

#[test]
fn f10_a_copy_is_found_through_another_copy() {
    // One irradiation, saved at two moments; a third file names only the second moment.
    let exam = Folder::new();
    for (name, event, time, sop_instance) in [
        ("IM1", "1.9.1", "101500", "1.1.1"),
        ("IM2", "1.9.1", "101507", "1.1.2"),
        ("IM3", "", "101507", "1.1.3"),
    ] {
        exam.image(
            name,
            Image {
                dose: "2",
                event,
                time,
                sop_instance,
                ..Image::default()
            },
        );
    }
    assert_eq!(doses(&exam.scan().records[0]).len(), 1);
}

#[test]
fn f06_the_value_of_a_composite_counts_when_no_shot_has_one() {
    let exam = Folder::new();
    for (name, dose, time, event) in [
        ("IM1", "", "101500", "1.9.1"),
        ("IM2", "", "101502", "1.9.2"),
        ("IM3", "3.5", "101503", "1.9.1\\1.9.2"),
    ] {
        exam.image(
            name,
            Image {
                dose,
                time,
                event,
                ..Image::default()
            },
        );
    }
    assert_eq!(
        rows(&exam.scan()),
        ["15/01/2023 | RX TORACE PA | 16 - 60 | 3.50e-05 | images 2"]
    );
}

#[test]
fn f06_a_picture_of_several_shots_that_have_no_picture_is_one() {
    // It names two irradiations, but nothing else was saved of either.
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            event: "1.9.1\\1.9.2",
            ..Image::default()
        },
    );
    exam.image(
        "IM2",
        Image {
            event: "1.9.1",
            time: "101600",
            ..Image::default()
        },
    );
    assert_eq!(doses(&exam.scan().records[0]).len(), 2);
}

#[test]
fn f28_reports_too_large_to_match_are_left_out_and_counted() {
    let exam = Folder::new();
    let values: Vec<String> = (1..=600).map(|i| format!("{i}e-07")).collect();
    let lines: Vec<_> = values.iter().map(|value| (value.as_str(), "")).collect();
    let report = Report {
        doses: &lines,
        ..Report::default()
    };
    // Merging the second report would compare 360,000 pairs.
    exam.report("SR1", report).report("SR2", report);
    let result = exam.scan();
    assert_eq!(result.records[0].images_taken, 600);
    assert_eq!(result.report.unread_reports, 1);
    assert!(result.records[0].unread_report);
}

#[test]
fn f13_the_doubt_is_said_in_the_notes_and_in_the_warnings() {
    let device = ["ACME", "ROOM", "R1", "1"];
    let archive = Folder::new();
    for (study_uid, date, dose, report) in [
        ("1.1", "20240101", "0.000015", "1.5e-05"),
        ("1.2", "20240301", "0.0015", ""),
        ("1.3", "20240401", "1.5", "1.5e-05"),
    ] {
        let image = Image {
            study_uid,
            date,
            dose,
            device,
            ..Image::default()
        };
        archive.image(&format!("{study_uid}/IM"), image);
        if !report.is_empty() {
            let line = Report {
                study_uid,
                date,
                doses: &[(report, "")],
                ..Report::default()
            };
            archive.report(&format!("{study_uid}/SR"), line);
        }
    }
    let result = archive.scan();
    assert_eq!(result.report.unit_uncertain_studies, 1);
    let warnings = |choice: DapChoice| result.report.warnings(UiLang(Lang::En), choice).join("\n");
    assert!(warnings(DapChoice::Auto).contains("not certain"));
    // A unit that the user forces is their own choice.
    assert!(!warnings(DapUnit::GyM2.into()).contains("not certain"));
    assert!(notes(&result).contains("01/03/2024"));
    // Nor is one highlighted as doubtful: nothing would say why.
    let doubtful = |choice: DapChoice| {
        let daps = result.records.iter().flat_map(|r| r.daps_for(choice));
        daps.filter(|dap| dap.doubtful).count()
    };
    assert_eq!(doubtful(DapChoice::Auto), 1);
    assert_eq!(doubtful(DapUnit::DGyCm2.into()), 0);
}

#[test]
fn f11_an_exam_of_two_devices_is_counted_once_and_a_forced_unit_holds_for_both() {
    let (room, portable) = (["ACME", "ROOM", "R1", "1"], ["ACME", "PORTABLE", "P1", "2"]);
    let archive = Folder::new();
    let exam = Image {
        study_uid: "1.3",
        ..Image::default()
    };
    archive.image(
        "both/IM1",
        Image {
            device: room,
            dose: "2",
            time: "101500",
            ..exam
        },
    );
    archive.image(
        "both/IM2",
        Image {
            device: portable,
            dose: "0.0025",
            time: "101600",
            ..exam
        },
    );
    archive.report(
        "both/SR",
        Report {
            study_uid: "1.3",
            doses: &[("2e-05", ""), ("2.5e-03", "")],
            ..Report::default()
        },
    );
    let result = archive.scan();
    let record = &result.records[0];
    let cells = |choice: DapChoice| {
        let daps = record.daps_for(choice).iter();
        daps.map(|dap| (dap.cell.clone(), dap.from_report))
            .collect::<Vec<_>>()
    };
    let images = |doses: [&str; 2]| doses.map(|dose| (dose.to_string(), false)).to_vec();
    // Each line of the report is that of one picture: two images, not four.
    assert_eq!(
        cells(DapChoice::Auto),
        images(["2.00e-05 Gy.m2", "2.50e-03 Gy.m2"])
    );
    assert_eq!(record.images_taken, 2);
    assert_eq!(record.proven_units, [DapUnit::DGyCm2, DapUnit::GyM2]);
    let units = result.report.auto_units;
    assert_eq!((units.dgycm2, units.gym2, units.by_report), (1, 0, 1));
    // Forced, both are read alike.
    assert_eq!(
        record.daps_for(DapUnit::GyM2.into())[0].cell,
        "2.00e+00 Gy.m2"
    );
    assert_eq!(
        record.daps_for(DapUnit::DGyCm2.into())[1].cell,
        "2.50e-08 Gy.m2"
    );
}

#[test]
fn f11_a_size_guess_for_the_second_device_is_said_too() {
    let (room, portable) = (["ACME", "ROOM", "R1", "1"], ["ACME", "PORTABLE", "P1", "2"]);
    let archive = Folder::new();
    let both = Image {
        study_uid: "1.1",
        ..Image::default()
    };
    // The report shows the room's unit; nothing but its size the portable's.
    archive.image(
        "1/IM1",
        Image {
            device: room,
            dose: "2",
            time: "101500",
            ..both
        },
    );
    archive.report(
        "1/SR",
        Report {
            study_uid: "1.1",
            doses: &[("2e-05", "")],
            ..Report::default()
        },
    );
    for (path, study_uid, time, dose) in [
        ("1/IM2", "1.1", "101600", "0.000015"),
        ("2/IM1", "1.2", "111500", "0.00002"),
        ("3/IM1", "1.3", "121500", "0.000008"),
    ] {
        let image = Image {
            study_uid,
            time,
            dose,
            device: portable,
            ..Image::default()
        };
        archive.image(path, image);
    }
    let result = archive.scan();
    assert_eq!(result.report.size_guessed_studies, 3);
    assert!(warnings(&result).contains("too small to be dGy·cm²: 3."));
}

#[test]
fn f07_sums_under_other_names_leave_a_report_of_sums_only_with_no_exposure() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "1.5",
            ..Image::default()
        },
    );
    exam.sr(
        "SR",
        XRAY_DOSE_SR,
        STUDY,
        vec![container(
            ACCUMULATED,
            vec![
                number(("X1", "Dose Area Product"), "1.5e-05", "Gy.m2"),
                // A sum in a unit that is not known loses no exposure.
                number(("X2", "Dose Area Product"), "3", "rad.ft2"),
            ],
        )],
    );
    let result = exam.scan();
    assert_eq!(doses(&result.records[0]), ["1.50e-05"]);
    assert_eq!(result.report.dose_reports, 1);
    assert_eq!(result.report.unread_reports, 0);
}

#[test]
fn f16_only_a_dose_area_unit_makes_a_figure_a_dose() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "1.5",
            ..Image::default()
        },
    );
    // The figures a CT report holds: none is a dose-area product.
    exam.sr(
        "SR",
        XRAY_DOSE_SR,
        STUDY,
        vec![container(
            EVENT,
            vec![
                number(("113838", "DLP"), "46.57", "mGy.cm"),
                number(("113830", "Mean CTDIvol"), "5", "mGy"),
                number(("113813", "CT Dose Length Product Total"), "100", "mGy.cm"),
                number(("X1", "Dose Area Product Rate"), "3", "uGy.m2.s-1"),
                number(("X2", "DAP rate"), "3", "uGy.m2/min"),
            ],
        )],
    );
    let result = exam.scan();
    assert_eq!(doses(&result.records[0]), ["1.50e-05"]);
    assert_eq!(result.report.unread_reports, 0);
}

#[test]
fn f16_a_unit_may_end_in_punctuation_but_not_go_on() {
    for (unit, read) in [
        ("Gy.m2)", true),
        ("Gy.m2.", true),
        ("Gy.m2x", false),
        ("Gy.m2.K", false),
        ("Gy.m23", false),
    ] {
        let exam = Folder::new();
        let report = number(("X1", "DAP"), "2.1e-05", unit);
        exam.sr(
            "SR",
            XRAY_DOSE_SR,
            STUDY,
            vec![container(EVENT, vec![report])],
        );
        let result = exam.scan();
        let found = result.records.first().map(doses).unwrap_or_default();
        assert_eq!(!found.is_empty(), read, "{unit}");
        assert_eq!(result.report.unread_reports, u64::from(!read), "{unit}");
    }
}

#[test]
fn f16_a_report_of_no_exam_is_named_in_the_notes() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "1.5",
            ..Image::default()
        },
    );
    let report = number(DAP, "2.1e-05", "Gy.m2");
    exam.sr(
        "LOST",
        XRAY_DOSE_SR,
        "",
        vec![container(EVENT, vec![report])],
    );
    let result = exam.scan();
    assert_eq!(result.report.unplaced_reports, 1);
    assert!(warnings(&result).contains("LOST"));
    assert!(notes(&result).contains("do not say which exam"));
}

#[test]
fn f15_an_unambiguous_comma_is_read_and_a_screenshot_is_no_false_alarm() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "8,2",
            time: "101500",
            ..Image::default()
        },
    );
    // A screenshot beside a radiograph does not count, readable or not.
    let shot = Image {
        dose: "1.5 dGy.cm2",
        class: SECONDARY_CAPTURE,
        ..Image::default()
    };
    exam.image("SC", shot);
    let result = exam.scan();
    assert_eq!(doses(&result.records[0]), ["8.20e-05"]);
    assert_eq!(result.report.unreadable_dose_studies, 0);

    // "1,234" may be 1234: it is not guessed, and the exam is not said to have
    // no recorded value.
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            dose: "1,234",
            ..Image::default()
        },
    );
    let result = exam.scan();
    assert!(doses(&result.records[0]).is_empty());
    assert!(result.records[0].unreadable_dose && !result.records[0].no_dose);
    assert!(warnings(&result).contains("not a readable number: 1."));
    let italian = workbook(&result, Lang::It)
        .pop()
        .unwrap()
        .1
        .concat()
        .join("\n");
    assert!(italian.contains("non è un numero leggibile") && italian.contains("15/01/2023"));
}

#[test]
fn f43_the_files_of_an_exam_must_agree_on_the_date_of_birth() {
    let age = |births: [&str; 2]| {
        let exam = Folder::new();
        for (name, birth) in ["IM1", "IM2"].into_iter().zip(births) {
            exam.image(
                name,
                Image {
                    age: "",
                    ..Image::default()
                },
            );
            exam.edit(name, |object| {
                object.put(words(Tag(0x0010, 0x0030), VR::DA, birth));
            });
        }
        exam.scan().records[0].age
    };
    assert_eq!(age(["19800101", "19800102"]), None);
    assert_eq!(age(["19800101", "UNKNOWN"]), None);
    // The same day written the old way, and a file that gives none.
    assert_eq!(age(["19800101", "1980.01.01"]), Some(AgeGroup::From17To60));
    assert_eq!(age(["", "19800101"]), Some(AgeGroup::From17To60));
}

#[cfg(unix)]
#[test]
fn f39_a_link_within_the_chosen_folder_is_no_loss() {
    use std::os::unix::fs::symlink;
    let exam = Folder::new();
    exam.image("10000/1.dcm", Image::default());
    symlink(exam.path(""), exam.path("10000/loop")).unwrap();
    symlink(exam.path("10000"), exam.path("again")).unwrap();
    let result = exam.scan();
    assert_eq!(result.records.len(), 1);
    assert_eq!(warnings(&result), "");
}

#[test]
fn f23_an_exam_with_every_value_is_not_named_and_one_without_any_only_once() {
    let exam = |second: &'static str, first: &'static str| {
        let exam = Folder::new();
        exam.image(
            "IM1",
            Image {
                dose: first,
                time: "101500",
                ..Image::default()
            },
        );
        exam.image(
            "IM2",
            Image {
                dose: second,
                time: "101600",
                ..Image::default()
            },
        );
        notes(&exam.scan())
    };
    assert!(!exam("2.5", "1.5").contains("fewer DAP values"));
    let none = exam("", "");
    assert!(none.contains("no recorded DAP") && !none.contains("fewer DAP values"));
    assert!(exam("", "1.5").contains("fewer DAP values than images taken"));
}

#[test]
fn f29_a_workbook_without_a_daily_sheet_says_why() {
    use dicom_to_excel::scan::StudyRecord;
    let archive = Folder::new();
    archive.image("IM1", Image::default());
    let mut result = archive.scan();
    let one = result.records[0].clone();
    let mut names = |count: usize| {
        result.records = (0..count)
            .map(|n| StudyRecord {
                exam_type: format!("RX {n}"),
                ..one.clone()
            })
            .collect();
        let sheets = workbook(&result, Lang::En);
        (sheets.len(), notes(&result))
    };
    let (sheets, said) = names(16_000);
    assert!(sheets == 4 && !said.contains("no daily summary"), "{said}");
    let (sheets, said) = names(16_001);
    assert_eq!(sheets, 3);
    assert!(said.contains("no daily summary"), "{said}");
}

// F-34 has no test in the report, only a script; these are its parts.

#[cfg(unix)]
#[test]
fn f34_a_pipe_is_refused_and_not_waited_for() {
    let archive = Folder::new();
    archive.image("in/IM1", Image::default());
    let pipe = archive.path("pipe.xlsx");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let mut program = Command::new(env!("CARGO_BIN_EXE_dicom_to_excel"))
        .arg(archive.path("in"))
        .arg("-o")
        .arg(&pipe)
        .args(["--ui-lang", "en"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while program.try_wait().unwrap().is_none() {
        if started.elapsed().as_secs() > 60 {
            program.kill().unwrap();
            panic!("still waiting for the pipe");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let output = program.wait_with_output().unwrap();
    assert!(!output.status.success());
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("not a regular file"), "{said}");
}

#[test]
fn f34_an_old_leftover_goes_with_the_next_export_and_nothing_else() {
    let archive = Folder::new();
    archive.image("in/IM1", Image::default());
    let out = archive.path("out");
    std::fs::create_dir_all(out.join(".dicom_to_excel-dir.tmp")).unwrap();
    let day_old = std::time::SystemTime::now() - std::time::Duration::from_secs(25 * 60 * 60);
    let make = |name: &str, old: bool| {
        let file = std::fs::File::create(out.join(name)).unwrap();
        if old {
            file.set_modified(day_old).unwrap();
        }
        out.join(name)
    };
    let left = make(".dicom_to_excel-killed.tmp", true);
    // Another export may be writing this one.
    let fresh = make(".dicom_to_excel-busy.tmp", false);
    // Not ours.
    let other = make("notes.tmp", true);
    let kept = make(".dicom_to_excel-old.txt", true);
    let target = out.join("out.xlsx");
    assert!(run(&archive.path("in"), &target).status.success());
    assert!(target.exists() && !left.exists());
    assert!(fresh.exists() && other.exists() && kept.exists());
    assert!(out.join(".dicom_to_excel-dir.tmp").is_dir());
}

#[test]
fn f34_a_long_note_does_not_make_a_row_taller_than_excel_allows() {
    let archive = Folder::new();
    for n in 0..3000 {
        archive.image(
            &format!("{n}/IM1"),
            Image {
                study_uid: &format!("1.7.{n}"),
                event: "1.9.1",
                ..Image::default()
            },
        );
    }
    let target = archive.path("out.xlsx");
    assert!(run(&archive.path(""), &target).status.success());
    let mut book = zip::ZipArchive::new(std::fs::File::open(target).unwrap()).unwrap();
    let names: Vec<String> = book
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    let mut heights = Vec::new();
    for name in names
        .iter()
        .filter(|name| name.contains("worksheets/sheet"))
    {
        let mut sheet = String::new();
        std::io::Read::read_to_string(&mut book.by_name(name).unwrap(), &mut sheet).unwrap();
        for height in sheet.split(" ht=\"").skip(1) {
            heights.push(height.split('"').next().unwrap().parse::<f64>().unwrap());
        }
    }
    let tallest = heights.iter().copied().fold(0.0, f64::max);
    assert!(
        (400.0..=409.0).contains(&tallest),
        "the tallest row is {tallest} points"
    );
}

/// F-24's "same pattern": a report's values stored as `UN` are read too.
#[test]
fn f24_a_report_value_of_unknown_vr_is_read() {
    let unknown = |item: &mut InMemDicomObject, tag: Tag| {
        let text = item.element(tag).unwrap().to_str().unwrap().into_owned();
        item.put(DataElement::new(
            tag,
            VR::UN,
            PrimitiveValue::from(text.into_bytes()),
        ));
    };
    let mut dose = number(DAP, "1.5e-05", "Gy.m2");
    dose.update_value(Tag(0x0040, 0xA300), |value| {
        for measured in value.items_mut().unwrap() {
            unknown(measured, Tag(0x0040, 0xA30A));
        }
    });
    let mut began = started("20230115101500");
    unknown(&mut began, Tag(0x0040, 0xA120));
    let exam = Folder::new();
    exam.sr(
        "SR",
        XRAY_DOSE_SR,
        STUDY,
        vec![container(EVENT, vec![began, dose])],
    );
    assert_eq!(doses(&exam.scan().records[0]), ["1.50e-05 (report)"]);
}

/// What was asked for is repeated without its control codes too.
#[test]
fn f32_arguments_are_repeated_without_control_codes() {
    let archive = Folder::new();
    archive.image("in/IM1", Image::default());
    let source = archive.path("in");
    let target = archive.path("out.xlsx");
    let clear = "\u{1b}[2J";
    for (source, target, options) in [
        (&source, &target, &["--year", clear][..]),
        (&source, &target, &["--from", clear]),
        (&archive.path(clear), &target, &[]),
        (&source, &archive.path(&format!("{clear}/out.xlsx")), &[]),
    ] {
        let output = run_with(source, target, options);
        let said = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        assert!(!said.contains('\u{1b}'), "{options:?}: {said:?}");
    }
}

#[test]
fn reports_that_say_nothing_of_when_they_were_written_do_not_follow_their_names() {
    // One report for each shot, without start time, write time or UID. The image's value includes the screening.
    let shots = [
        ("2.6", "1.9.3.0"),
        ("2.6", "1.9.3.1"),
        ("2.6", "1.9.3.2"),
        ("8.1", "1.9.3.3"),
    ];
    let listed = |names: [usize; 4]| {
        let exam = Folder::new();
        let image = Image {
            dose: "0.079",
            event: "1.9.3.2",
            ..Image::default()
        };
        exam.image("IM1", image);
        for (name, (value, event)) in names.iter().zip(shots) {
            let shot = container(EVENT, vec![number(DAP, value, "mGy.cm2"), event_uid(event)]);
            exam.sr(&format!("SR{name}"), XRAY_DOSE_SR, STUDY, vec![shot]);
        }
        let result = exam.scan();
        (doses(&result.records[0]), result.records[0].report_conflict)
    };
    for a in 0..4 {
        for b in (0..4).filter(|&b| b != a) {
            for c in (0..4).filter(|&c| c != a && c != b) {
                let names = [a, b, c, 6 - a - b - c];
                // The shot's own value, not the image's sum, and nothing to report.
                let expected = [
                    "2.60e-07",
                    "2.60e-07 (report)",
                    "2.60e-07 (report)",
                    "8.10e-07 (report)",
                ];
                let (doses, conflict) = listed(names);
                assert_eq!(doses, expected, "{names:?}");
                assert!(!conflict, "{names:?}");
            }
        }
    }
}

/// HAND(S) is no second kind of exam (D16), and the level of the spine stays when a slash writes it (D2).
#[test]
fn a_plural_in_brackets_and_a_spine_level_with_a_slash_are_read() {
    let cases = [
        ("HAND(S) PA", "RX MANO PA"),
        ("WRIST(S) AP", "RX POLSO AP"),
        ("Knee(s) AP", "RX GINOCCHIO AP"),
        ("C/SPINE LAT", "RX COLONNA CERVICALE LL"),
        ("T/SPINE AP", "RX COLONNA DORSALE AP"),
        ("D/SPINE", "RX COLONNA DORSALE"),
        ("L/SPINE", "RX COLONNA LOMBARE"),
        ("LS/SPINE", "RX COLONNA LOMBOSACRALE"),
        ("T/L SPINE", "RX COLONNA DORSOLOMBARE"),
        ("TL/SPINE", "RX COLONNA DORSOLOMBARE"),
        // With a space it may be a side, as in the files of another language: it stays.
        ("POLSO (S)", "RX POLSO S"),
        // Shortened words of the spine, which would each be an exam of their own.
        ("CERV SPINE LAT", "RX COLONNA CERVICALE LL"),
        ("THOR SPINE AP", "RX COLONNA DORSALE AP"),
        ("LUMB SPINE", "RX COLONNA LOMBARE"),
        ("SPINE CERV", "RX COLONNA CERVICALE"),
        ("COLONNA DORS", "RX COLONNA DORSALE"),
        ("RACHIDE LOMB AP", "RX COLONNA LOMBARE AP"),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .map(|(raw, right)| (raw, right, named(&[raw])))
        .filter(|(_, right, found)| found != *right)
        .map(|(raw, _, found)| format!("{raw} -> {found}"))
        .collect();
    assert_eq!(wrong, Vec::<String>::new());
}

/// A dose report that lists the shots says all that a screenshot's total does. A
/// screenshot that states more than the report adds up to is named all the same.
#[test]
fn a_screenshot_beside_a_report_that_lists_the_shots_is_not_counted() {
    let lines = [("0.00001", "101500"), ("0.00002", "101600")];
    let listed = ["1.00e-05 (report)", "2.00e-05 (report)"];
    let picture = Image {
        dose: "",
        ..Image::default()
    };
    for (total, radiographs, says_more) in [
        ("3", true, false),
        ("2", true, false),
        ("4", true, true),
        ("3", false, false),
    ] {
        let exam = Folder::new();
        if radiographs {
            for (name, time) in [("IM1", "101500"), ("IM2", "101600")] {
                exam.image(name, Image { time, ..picture });
            }
        }
        exam.image(
            "SC",
            Image {
                class: SECONDARY_CAPTURE,
                time: "101700",
                dose: total,
                ..picture
            },
        );
        exam.report(
            "SR",
            Report {
                doses: &lines,
                ..Report::default()
            },
        );
        let result = exam.scan();
        let record = &result.records[0];
        assert_eq!(doses(record), listed, "{total} {radiographs}");
        assert_eq!(record.images_taken, 2, "{total} {radiographs}");
        assert_eq!(record.report_conflict, says_more, "{total} {radiographs}");
        assert_eq!(
            notes(&result).contains("a screenshot states more"),
            says_more
        );
    }
}

/// Left aside, a screenshot still shows which unit its device writes.
#[test]
fn a_screenshot_left_aside_still_shows_the_unit_of_its_device() {
    let archive = Folder::new();
    let screenshot = Image {
        class: SECONDARY_CAPTURE,
        device: ["Maker", "Model", "Room 1", ""],
        ..Image::default()
    };
    // In Gy·m², as the report of this one-shot exam shows.
    archive.image(
        "a/SC",
        Image {
            study_uid: "1.9.1",
            dose: "0.000012",
            ..screenshot
        },
    );
    archive.report(
        "a/SR",
        Report {
            study_uid: "1.9.1",
            doses: &[("0.000012", "")],
            ..Report::default()
        },
    );
    archive.image(
        "b/SC",
        Image {
            study_uid: "1.9.2",
            date: "20230116",
            dose: "0.00002",
            ..screenshot
        },
    );
    let result = archive.scan();
    assert_eq!(doses(&result.records[0]), ["1.20e-05 (report)"]);
    assert_eq!(doses(&result.records[1]), ["2.00e-05"]);
}

/// DR-7: a report filed under another study gives the exam a second row, and the
/// notes name both.
#[test]
fn dr7_a_report_under_another_study_is_named() {
    let line = |value: &str| {
        let content = vec![event_uid("1.9.1"), number(DAP, value, "Gy.m2")];
        vec![container(EVENT, content)]
    };
    // With a value on the picture, and without one.
    for dose in ["1.5", ""] {
        let archive = Folder::new();
        archive.image(
            "IM1",
            Image {
                event: "1.9.1",
                dose,
                ..Image::default()
            },
        );
        archive.sr("SR", XRAY_DOSE_SR, "1.9.99", line("0.000015"));
        let result = archive.scan();
        assert_eq!(result.records.len(), 2, "{dose}");
        assert_eq!(result.report.shared_shots, 2, "{dose}");
        assert!(notes(&result).contains("Rows: 3+4"), "{}", notes(&result));
    }
}

/// An identifier that a device writes on everything ties nothing.
#[test]
fn dr7_an_identifier_found_everywhere_does_not_tie_the_archive_together() {
    let archive = Folder::new();
    for n in 0..10 {
        let (study_uid, dose) = (&format!("1.9.{n}"), &format!("1.{n}"));
        archive.image(
            &format!("IM{n}"),
            Image {
                study_uid,
                dose,
                event: "1.8.1",
                ..Image::default()
            },
        );
    }
    let content = vec![event_uid("1.8.1"), number(DAP, "0.000015", "Gy.m2")];
    archive.sr("SR", XRAY_DOSE_SR, "1.9.0", vec![container(EVENT, content)]);
    assert_eq!(archive.scan().report.shared_shots, 0);
}

/// Records: each exam's factor, and whether a value of it is highlighted.
fn factors(result: &ScanResult) -> Vec<(Option<i32>, bool)> {
    let exam = |r: &dicom_to_excel::scan::StudyRecord| {
        let highlighted = r.daps_auto.iter().any(|dap| dap.doubtful);
        (r.device_factor, highlighted)
    };
    result.records.iter().map(exam).collect()
}

/// DR-8: a device whose values are ten or a hundred times those of its dose
/// reports is named in all its exams, also in those without a report.
#[test]
fn dr8_a_device_that_differs_by_a_factor_is_named_in_all_its_exams() {
    // The report says 1.2e-05 Gy·m², which is 1.2 dGy·cm².
    let line = [("0.000012", "101500")];
    for (value, power) in [
        ("1.2", None),
        ("0.000012", None),
        ("12", Some(1)),
        ("120", Some(2)),
        ("13", None),
    ] {
        let archive = Folder::new();
        let picture = Image {
            device: ["Maker", "Model", "Room 1", ""],
            time: "101500",
            ..Image::default()
        };
        archive.image(
            "a/IM1",
            Image {
                study_uid: "1.9.1",
                dose: value,
                ..picture
            },
        );
        archive.report(
            "a/SR",
            Report {
                study_uid: "1.9.1",
                doses: &line,
                ..Report::default()
            },
        );
        // No report, and another device that nothing ties to the first.
        archive.image(
            "b/IM1",
            Image {
                study_uid: "1.9.2",
                date: "20230116",
                dose: "20",
                ..picture
            },
        );
        archive.image(
            "c/IM1",
            Image {
                study_uid: "1.9.3",
                date: "20230117",
                dose: "20",
                device: ["Maker", "Model", "Room 2", ""],
                ..picture
            },
        );
        let result = archive.scan();
        let marked = (power, power.is_some());
        assert_eq!(factors(&result), [marked, marked, (None, false)], "{value}");
        let warnings = |choice| result.report.warnings(UiLang(Lang::En), choice).join("\n");
        let said = |text: String| text.contains("constant factor: 2.");
        assert_eq!(said(warnings(DapChoice::Auto)), power.is_some(), "{value}");
        assert_eq!(said(warnings(DapChoice::DGyCm2)), power.is_some());
        assert!(!said(warnings(DapChoice::GyM2)));
        if let Some(power) = power {
            let times = format!("may be {} times too high", 10u32.pow(power as u32));
            let notes = notes(&result);
            assert!(
                notes.contains(&times) && notes.contains("Exams: 2"),
                "{notes}"
            );
        } else {
            assert!(!notes(&result).contains("wherever they can be compared"));
        }
    }
}

/// Shots are told apart by their identifier or their second. One agreement
/// clears a device, and a device that the files do not name is not judged.
#[test]
fn dr8_the_factor_needs_every_comparison_and_a_named_device() {
    let two_shots = [("0.000012", "101500"), ("0.00003", "101600")];
    let room = ["Maker", "Model", "Room 1", ""];
    // Beside the exam of two shots that reads ten times too high, another exam of
    // the device may agree with its report, or differ by another factor.
    for (device, other, power) in [
        (room, None, Some(1)),
        (room, Some("1.2"), None),
        (room, Some("120"), None),
        ([""; 4], None, None),
    ] {
        let archive = Folder::new();
        let picture = Image {
            device,
            ..Image::default()
        };
        for (name, time, dose) in [("IM1", "101500", "12"), ("IM2", "101600", "30")] {
            archive.image(
                &format!("a/{name}"),
                Image {
                    study_uid: "1.9.1",
                    time,
                    dose,
                    ..picture
                },
            );
        }
        archive.report(
            "a/SR",
            Report {
                study_uid: "1.9.1",
                doses: &two_shots,
                ..Report::default()
            },
        );
        if let Some(dose) = other {
            archive.image(
                "b/IM1",
                Image {
                    study_uid: "1.9.2",
                    dose,
                    ..picture
                },
            );
            let line = vec![number(DAP, "0.000012", "Gy.m2")];
            archive.sr("b/SR", XRAY_DOSE_SR, "1.9.2", vec![container(EVENT, line)]);
        }
        let found: Vec<_> = factors(&archive.scan()).iter().map(|f| f.0).collect();
        assert!(
            found.iter().all(|&f| f == power),
            "{device:?} {other:?} {found:?}"
        );
    }
    // By identifier, with no time on either side.
    let archive = Folder::new();
    let mut lines = Vec::new();
    for (name, event, dose, value) in [
        ("IM1", "1.8.1", "12", "0.000012"),
        ("IM2", "1.8.2", "30", "0.00003"),
    ] {
        archive.image(
            name,
            Image {
                event,
                dose,
                device: room,
                ..Image::default()
            },
        );
        let line = vec![event_uid(event), number(DAP, value, "Gy.m2")];
        lines.push(container(EVENT, line));
    }
    archive.sr("SR", XRAY_DOSE_SR, STUDY, lines);
    assert_eq!(factors(&archive.scan()), [(Some(1), true)]);
}

/// A picture that holds the screening and its shot added up agrees with the
/// report, even where the sum is ten times the shot's own line.
#[test]
fn dr8_screening_added_to_a_shot_is_no_factor() {
    let archive = Folder::new();
    archive.image(
        "IM1",
        Image {
            // 1.08 of screening and 0.12 of the shot, in dGy·cm².
            dose: "1.2",
            time: "101500",
            device: ["Maker", "Model", "Room 1", ""],
            ..Image::default()
        },
    );
    archive.report(
        "SR",
        Report {
            doses: &[("0.0000108", "101450"), ("0.0000012", "101500")],
            ..Report::default()
        },
    );
    let result = archive.scan();
    // The report's value of the shot stands for the picture (D4).
    assert_eq!(doses(&result.records[0]), ["1.08e-05 (report)", "1.20e-06"]);
    assert_eq!(factors(&result), [(None, false)]);
}
