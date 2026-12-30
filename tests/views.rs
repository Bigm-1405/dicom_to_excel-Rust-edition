//! One row for each name an exam gives, so that a value stands beside its projection; and one row where the values
//! cannot be told apart.
mod audit_support;
mod common;

use audit_support::*;
use common::{Image, SECONDARY_CAPTURE};
use dicom_core::{Tag, VR};

/// A picture of the default study, `seconds` after ten o'clock.
fn picture<'a>(description: &'a str, dose: &'a str) -> Image<'a> {
    Image {
        description,
        dose,
        ..Image::default()
    }
}

/// One exposure of a dose report: its figure in Gy·m², and as far as given its Acquisition Protocol, the second it
/// started after ten o'clock and its Irradiation Event UID.
type Line<'a> = (&'a str, &'a str, Option<u8>, &'a str);

fn report(exam: &Folder, lines: &[Line]) {
    let content = lines.iter().map(|&(figure, protocol, second, event)| {
        let mut parts = vec![number(DAP, figure, "Gy.m2")];
        if !protocol.is_empty() {
            parts.push(text(("125203", "Acquisition Protocol"), protocol));
        }
        if let Some(second) = second {
            parts.push(started(&format!("202301151000{second:02}")));
        }
        if !event.is_empty() {
            parts.push(event_uid(event));
        }
        container(EVENT, parts)
    });
    exam.sr("SR", XRAY_DOSE_SR, STUDY, content.collect());
    exam.edit("SR", |object| {
        object.put(words(Tag(0x0008, 0x1030), VR::LO, ""));
    });
}

/// The rows without the date and the age, which all of these exams share.
fn listed(exam: &Folder) -> Vec<String> {
    rows(&exam.scan())
        .iter()
        .map(|row| row.replace("15/01/2023 | ", "").replace("16 - 60 | ", ""))
        .collect()
}

#[test]
fn view_position_names_the_projection_where_no_description_does() {
    let exam = Folder::new();
    exam.image(
        "IM1",
        Image {
            view: "PA",
            time: "100000",
            ..picture("CHEST", "1")
        },
    );
    exam.image(
        "IM2",
        Image {
            view: "LL",
            time: "100100",
            ..picture("CHEST", "4")
        },
    );
    assert_eq!(
        listed(&exam),
        [
            "RX TORACE PA | 1.00e-05 | images 1",
            "RX TORACE LL | 4.00e-05 | images 1"
        ]
    );
}

#[test]
fn the_dose_report_names_the_projection_of_each_irradiation() {
    let exam = Folder::new();
    for (name, dose, time, event) in [("IM1", "1", "100000", "9.1"), ("IM2", "4", "100100", "9.2")]
    {
        let shot = picture("CHEST", dose);
        exam.image(
            name,
            Image {
                time,
                event,
                ..shot
            },
        );
    }
    report(
        &exam,
        &[
            ("1e-5", "CHEST PA", Some(0), "9.1"),
            ("4e-5", "CHEST LAT", Some(59), "9.2"),
        ],
    );
    assert_eq!(
        listed(&exam),
        [
            "RX TORACE PA | 1.00e-05 | images 1",
            "RX TORACE LL | 4.00e-05 | images 1"
        ]
    );
}

#[test]
fn an_exam_known_from_its_report_alone_has_a_row_for_each_projection() {
    let exam = Folder::new();
    report(
        &exam,
        &[
            ("1e-5", "CHEST PA", Some(0), ""),
            ("4e-5", "CHEST LAT", Some(30), ""),
        ],
    );
    assert_eq!(
        listed(&exam),
        [
            "RX TORACE PA | 1.00e-05 (report) | images 1",
            "RX TORACE LL | 4.00e-05 (report) | images 1"
        ]
    );
}

#[test]
fn a_shot_that_left_no_picture_is_listed_under_its_own_projection() {
    let exam = Folder::new();
    let pa = picture("CHEST PA", "1");
    exam.image(
        "IM1",
        Image {
            time: "100000",
            ..pa
        },
    );
    report(
        &exam,
        &[
            ("1e-5", "CHEST PA", Some(0), ""),
            ("4e-5", "CHEST LAT", Some(30), ""),
        ],
    );
    assert_eq!(
        listed(&exam),
        [
            "RX TORACE PA | 1.00e-05 | images 1",
            "RX TORACE LL | 4.00e-05 (report) | images 1"
        ]
    );
}

#[test]
fn a_value_of_the_report_alone_that_names_no_projection_goes_with_the_only_one() {
    let exam = Folder::new();
    let pa = picture("CHEST PA", "1");
    exam.image(
        "IM1",
        Image {
            time: "100000",
            ..pa
        },
    );
    report(
        &exam,
        &[("1e-5", "", Some(0), ""), ("2e-5", "", Some(30), "")],
    );
    assert_eq!(
        listed(&exam),
        ["RX TORACE PA | 1.00e-05, 2.00e-05 (report) | images 2"]
    );
}

#[test]
fn a_picture_without_a_value_gives_its_projection_to_the_same_shot() {
    let exam = Folder::new();
    for (name, description, dose, instance) in [
        ("IM1", "CHEST", "1", "2.1"),
        ("IM2", "CHEST LAT", "", "2.2"),
    ] {
        let shot = picture(description, dose);
        let (sop_instance, event) = (instance, "9.1");
        exam.image(
            name,
            Image {
                sop_instance,
                event,
                ..shot
            },
        );
    }
    assert_eq!(listed(&exam), ["RX TORACE LL | 1.00e-05 | images 1"]);
}

#[test]
fn the_total_on_a_screenshot_is_not_shared_out() {
    let exam = Folder::new();
    exam.image("IM1", picture("CHEST PA", ""));
    exam.image(
        "IM2",
        Image {
            time: "100100",
            ..picture("CHEST LAT", "")
        },
    );
    exam.image(
        "IM3",
        Image {
            class: SECONDARY_CAPTURE,
            ..picture("", "5")
        },
    );
    assert_eq!(listed(&exam), ["RX TORACE | 5.00e-05 | images 2"]);
}

/// Both values are 0.0 in the images, so nothing says which line of the report is whose. A guess would put a
/// figure under the wrong projection.
#[test]
fn where_the_report_cannot_be_paired_with_the_pictures_nothing_is_split() {
    let exam = Folder::new();
    for (name, view) in [("IM1", "PA"), ("IM2", "LL")] {
        let shot = picture("CHEST", "0.0");
        exam.image(name, Image { view, ..shot });
    }
    report(&exam, &[("1.7e-7", "", None, ""), ("2.6e-7", "", None, "")]);
    assert_eq!(listed(&exam), ["RX TORACE | 1.70e-07, 2.60e-07 | images 2"]);
}

#[test]
fn a_report_line_and_its_picture_without_a_value_are_not_counted_on_two_rows() {
    let exam = Folder::new();
    for (name, dose, instance) in [("IM1", "1", "2.1"), ("IM2", "", "2.2")] {
        let shot = picture("CHEST", dose);
        exam.image(
            name,
            Image {
                sop_instance: instance,
                ..shot
            },
        );
    }
    report(
        &exam,
        &[
            ("1e-5", "CHEST LAT", None, ""),
            ("6e-4", "CHEST PA", None, ""),
        ],
    );
    assert_eq!(
        listed(&exam),
        ["RX TORACE | 1.00e-05, 6.00e-04 (report) | images 2"]
    );
}

#[test]
fn both_knees_are_not_counted_twice_where_the_report_names_no_side() {
    let exam = Folder::new();
    for (name, description, instance) in [
        ("IM1", "KNEE RIGHT AP", "2.1"),
        ("IM2", "KNEE LEFT AP", "2.2"),
    ] {
        let shot = picture(description, "");
        exam.image(
            name,
            Image {
                sop_instance: instance,
                ..shot
            },
        );
    }
    report(
        &exam,
        &[("1e-5", "KNEE AP", None, ""), ("2e-5", "KNEE AP", None, "")],
    );
    assert_eq!(
        listed(&exam),
        ["RX GINOCCHIO AP | 1.00e-05 (report), 2.00e-05 (report) | images 2"]
    );
}

#[test]
fn values_that_no_line_names_beside_pictures_without_one_stay_together() {
    let exam = Folder::new();
    for (name, description, instance) in [("IM1", "CHEST PA", "2.1"), ("IM2", "KNEE AP", "2.2")] {
        let shot = picture(description, "");
        exam.image(
            name,
            Image {
                sop_instance: instance,
                ..shot
            },
        );
    }
    report(&exam, &[("1e-5", "", None, ""), ("2e-5", "", None, "")]);
    let result = exam.scan();
    assert_eq!(result.records.len(), 1, "{:?}", rows(&result));
    assert_eq!(result.records[0].images_taken, 2);
    assert!(notes(&result).contains("15/01/2023"));
}

/// A hand in three projections, described as `series` on every picture and as `visit` for the study as a whole, each
/// picture with the ViewPosition given.
fn hand(series: &str, visit: &str, positions: &[&str]) -> Vec<String> {
    let exam = Folder::new();
    for (n, position) in positions.iter().enumerate() {
        let (name, time) = (format!("IM{n}"), format!("10{n:02}00"));
        let shot = picture(series, "1");
        exam.image(
            &name,
            Image {
                view: position,
                time: &time,
                ..shot
            },
        );
        exam.edit(&name, |object| {
            object.put(words(Tag(0x0008, 0x1030), VR::LO, visit));
        });
    }
    let names = exam.scan().records.into_iter();
    names.map(|record| record.exam_type).collect()
}

#[test]
fn a_projection_in_the_name_of_the_visit_is_not_put_on_every_picture() {
    let all = ["RX MANO PA", "RX MANO OBL", "RX MANO LL"];
    let positions = ["PA", "LLO", "LATERAL"];
    assert_eq!(hand("HAND", "HAND PA", &positions), all);
    // Nor is one that the description of every picture repeats.
    assert_eq!(hand("HAND PA", "HAND PA", &positions), all);
    // Even where only one picture says otherwise.
    assert_eq!(
        hand("HAND PA", "", &["", "", "LATERAL"]),
        ["RX MANO PA", "RX MANO LL"]
    );
    // What says nothing of itself takes nothing from the visit once another picture differs.
    assert_eq!(
        hand("HAND", "HAND PA", &["", "LATERAL"]),
        ["RX MANO", "RX MANO LL"]
    );
    // With nothing against it, the visit's projection is that of its pictures.
    assert_eq!(hand("HAND", "HAND PA", &["", ""]), ["RX MANO PA"]);
    assert_eq!(hand("HAND", "HAND PA", &["PA", "PA"]), ["RX MANO PA"]);
}

#[test]
fn a_view_tag_that_every_picture_shares_does_not_hide_their_descriptions() {
    let exam = Folder::new();
    for (name, description, time) in [
        ("IM1", "CHEST PA", "100000"),
        ("IM2", "CHEST LAT", "100100"),
    ] {
        let shot = picture(description, "1");
        exam.image(
            name,
            Image {
                view: "AP",
                time,
                ..shot
            },
        );
    }
    let types: Vec<_> = exam.scan().records.into_iter().collect();
    let types: Vec<_> = types
        .iter()
        .map(|record| record.exam_type.as_str())
        .collect();
    assert_eq!(types, ["RX TORACE PA", "RX TORACE LL"]);
}

#[test]
fn an_exam_kept_on_one_row_is_not_called_by_one_of_its_projections() {
    let exam = Folder::new();
    for (name, view, time) in [("IM1", "PA", "100000"), ("IM2", "LATERAL", "100100")] {
        // With no description of their own, they are called as the visit is.
        let shot = picture("", "");
        exam.image(name, Image { view, time, ..shot });
        exam.edit(name, |object| {
            object.put(words(Tag(0x0008, 0x1030), VR::LO, "CHEST PA"));
        });
    }
    exam.image(
        "IM3",
        Image {
            class: SECONDARY_CAPTURE,
            ..picture("", "5")
        },
    );
    assert_eq!(listed(&exam), ["RX TORACE | 5.00e-05 | images 2"]);
}
