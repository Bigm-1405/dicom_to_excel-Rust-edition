//! End-to-end tests of the command line, including the language matrix.

mod common;

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use calamine::{Data, Reader, Xlsx, open_workbook};

fn run_in(dir: &Path, args: &[&dyn AsRef<OsStr>]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dicom_to_excel"));
    command.current_dir(dir).stdin(Stdio::null());
    for arg in args {
        command.arg(arg.as_ref());
    }
    command.output().expect("start the program")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn assert_ok(output: &Output) {
    assert!(
        output.status.success(),
        "exit {:?}\n{}\n{}",
        output.status.code(),
        text(&output.stdout),
        text(&output.stderr)
    );
}

/// Sheet names and, for each, its rows as strings.
fn workbook(path: &Path) -> Vec<(String, Vec<Vec<String>>)> {
    let mut book: Xlsx<_> = open_workbook(path).expect("open the workbook");
    book.sheet_names()
        .into_iter()
        .enumerate()
        .map(|(sheet, name)| {
            let rows = book
                .worksheet_range(&name)
                .expect("read the sheet")
                .rows()
                .map(|row| {
                    row.iter()
                        .map(|cell| match cell {
                            Data::Empty => String::new(),
                            Data::Float(dose) if sheet == 0 => {
                                dicom_to_excel::domain::format_gym2(*dose)
                            }
                            Data::DateTime(day) if sheet == 0 => {
                                let (year, month, day, ..) = day.to_ymd_hms_milli();
                                format!("{day:02}/{month:02}/{year}")
                            }
                            other => other.to_string(),
                        })
                        .collect()
                })
                .collect();
            (name, rows)
        })
        .collect()
}

/// The exam types listed in the archive sheet (column B below the headers).
fn archive_types(sheets: &[(String, Vec<Vec<String>>)]) -> Vec<String> {
    sheets[0].1[2..].iter().map(|row| row[1].clone()).collect()
}

struct Interface {
    code: &'static str,
    scan_done: &'static str,
    saved: &'static str,
    by_month: &'static str,
    type_column: &'static str,
}

const INTERFACES: [Interface; 2] = [
    Interface {
        code: "it",
        scan_done: "Scansione completata: 6 file | 3 studi | 1 file non RX esclusi",
        saved: "Salvato →",
        by_month: "Conteggio esami per mese:",
        type_column: "TIPO ESAME",
    },
    Interface {
        code: "en",
        scan_done: "Scan done: 6 files | 3 studies | 1 non-X-ray files skipped",
        saved: "Saved →",
        by_month: "Exam count by month:",
        type_column: "EXAM TYPE",
    },
];

struct Book {
    code: &'static str,
    sheets: [&'static str; 3],
    dose_group: &'static str,
    notes_title: &'static str,
    title: &'static str,
    headers: [&'static str; 2],
    summary_title: &'static str,
    images_title: &'static str,
    daily_images_title: &'static str,
    total: &'static str,
    types: [&'static str; 3],
}

const BOOKS: [Book; 2] = [
    Book {
        code: "it",
        sheets: ["Archivio Esami RX", "Riepilogo Mensile", "Note"],
        dose_group: "DOSE DAP (vedi Note)",
        notes_title: "NOTE: LEGGERE PRIMA DI USARE I DATI",
        title: "ARCHIVIO ESAMI RX",
        headers: ["DATA ESAME", "TIPO ESAME"],
        summary_title: "RIEPILOGO MENSILE ESAMI",
        images_title: "RIEPILOGO MENSILE IMMAGINI",
        daily_images_title: "RIEPILOGO GIORNALIERO IMMAGINI",
        total: "TOTALE",
        types: ["RX TORACE PA", "RX GINOCCHIO LL", "RX PIEDE AP"],
    },
    Book {
        code: "en",
        sheets: ["X-Ray Exam Archive", "Monthly Summary", "Notes"],
        dose_group: "DAP DOSE (see Notes)",
        notes_title: "NOTES: READ BEFORE USING THE DATA",
        title: "X-RAY EXAM ARCHIVE",
        headers: ["EXAM DATE", "EXAM TYPE"],
        summary_title: "MONTHLY EXAM SUMMARY",
        images_title: "MONTHLY IMAGE SUMMARY",
        daily_images_title: "DAILY IMAGE SUMMARY",
        total: "TOTAL",
        types: ["XR CHEST PA", "XR KNEE LAT", "XR FOOT AP"],
    },
];

/// `it/it`, `it/en`, `en/it`, `en/en`: the two languages never affect each other.
#[test]
fn language_matrix() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in");
    common::sample_tree(&input);

    for ui in &INTERFACES {
        for book in &BOOKS {
            let case = format!("ui={} excel={}", ui.code, book.code);
            let target = dir.path().join(format!("{}-{}.xlsx", ui.code, book.code));
            let output = run_in(
                dir.path(),
                &[
                    &input,
                    &"-o",
                    &target,
                    &"--ui-lang",
                    &ui.code,
                    &"--excel-lang",
                    &book.code,
                ],
            );
            assert_ok(&output);
            let stdout = text(&output.stdout);

            // Interface language.
            for expected in [ui.scan_done, ui.saved, ui.by_month, ui.type_column] {
                assert!(stdout.contains(expected), "{case}: {expected}\n{stdout}");
            }
            // Exam names on the console follow the workbook language.
            for exam in book.types {
                assert!(stdout.contains(exam), "{case}: {exam}\n{stdout}");
            }

            // Workbook language.
            let sheets = workbook(&target);
            let names: Vec<&str> = sheets.iter().map(|(n, _)| n.as_str()).collect();
            assert_eq!(names, book.sheets, "{case}");
            let archive = &sheets[0].1;
            assert_eq!(archive[0][0], book.title, "{case}");
            assert_eq!(archive[1][..2], book.headers, "{case}");
            assert_eq!(archive_types(&sheets), book.types, "{case}");
            assert_eq!(archive[2][0], "15/01/2023", "{case}");
            assert_eq!(archive[0][6], book.dose_group, "{case}");
            assert_eq!(archive[2][6], "1.50e-05 Gy.m2", "{case}");
            assert_eq!(sheets[2].1[0][0], book.notes_title, "{case}");
            // Exams, an empty row, then the images: the same types in the
            // same order. The chest study has two pictures.
            let summary = &sheets[1].1;
            assert_eq!(summary.len(), 13, "{case}");
            assert_eq!(summary[0][0], book.summary_title, "{case}");
            assert_eq!(summary[5][0], book.total, "{case}");
            assert_eq!(summary[5].last().unwrap(), "3", "{case}");
            assert!(summary[6].iter().all(String::is_empty), "{case}");
            assert_eq!(summary[7][0], book.images_title, "{case}");
            assert_eq!(summary[8], summary[1], "{case}: the same columns");
            for (exams, images) in summary[2..5].iter().zip(&summary[9..12]) {
                assert_eq!(images[0], exams[0], "{case}: the same order");
                let pictures = if exams[0] == book.types[0] { "2" } else { "1" };
                assert_eq!(images.last().unwrap(), pictures, "{case}: {}", exams[0]);
            }
            assert_eq!(summary[12][0], book.total, "{case}");
            assert_eq!(summary[12].last().unwrap(), "4", "{case}");

            // Patient identity never leaves the source files.
            let everything = format!("{sheets:?}{stdout}{}", text(&output.stderr));
            assert!(!everything.contains("ZZSECRET"), "{case}");
        }
    }
}

/// The fill colour of one cell of the first sheet, read from the raw XML.
fn fill_of(path: &Path, cell: &str) -> Option<String> {
    fill_in(path, 1, cell)
}

/// The fill colour of a cell of the given sheet, counted from 1.
fn fill_in(path: &Path, sheet: usize, cell: &str) -> Option<String> {
    let mut archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut part = |name: &str| {
        let mut xml = String::new();
        let mut entry = archive.by_name(name).unwrap();
        entry.read_to_string(&mut xml).unwrap();
        xml
    };
    let sheet = part(&format!("xl/worksheets/sheet{sheet}.xml"));
    let styles = part("xl/styles.xml");

    let after = |text: &str, mark: &str| text.split_once(mark).map(|(_, rest)| rest.to_string());
    let number = |text: &str| text.split('"').next().unwrap().parse::<usize>().unwrap();
    let style = number(&after(&sheet, &format!("<c r=\"{cell}\" s=\""))?);
    let formats = after(&styles, "<cellXfs").unwrap();
    let format = formats.split("<xf ").nth(style + 1).unwrap();
    let fill = number(&after(format, "fillId=\"").unwrap());
    let fills = after(&styles, "<fills").unwrap();
    let pattern = fills.split("<fill>").nth(fill + 1).unwrap();
    let pattern = pattern.split("</fill>").next().unwrap();
    after(pattern, "rgb=\"").map(|rgb| rgb.split('"').next().unwrap().to_string())
}

/// The lines of the notes sheet, joined.
fn notes(sheets: &[(String, Vec<Vec<String>>)]) -> String {
    sheets[2]
        .1
        .iter()
        .map(|row| row[0].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn dose_column(sheets: &[(String, Vec<Vec<String>>)]) -> Vec<String> {
    sheets[0].1[2..].iter().map(|row| row[6].clone()).collect()
}

/// Every dose cell of each archive row, the empty ones at the end dropped.
fn dose_rows(sheets: &[(String, Vec<Vec<String>>)]) -> Vec<Vec<String>> {
    sheets[0].1[2..]
        .iter()
        .map(|row| {
            let mut doses = row[6..].to_vec();
            while doses.last().is_some_and(String::is_empty) {
                doses.pop();
            }
            doses
        })
        .collect()
}

/// `n` as the sheet writes a dose of `n` dGy·cm².
fn gy(n: u32) -> String {
    format!("{n}.00e-05 Gy.m2")
}

/// One study per list; each image is (file name, acquisition time, dose).
fn studies(root: &Path, studies: &[&[(&str, &str, &str)]]) {
    for (study, images) in studies.iter().enumerate() {
        for (name, time, dose) in *images {
            common::write_image(
                &root.join(format!("{study}/{name}")),
                &common::Image {
                    study_uid: &format!("1.2.826.0.7.{study}"),
                    date: &format!("2024030{}", study + 1),
                    time,
                    dose,
                    ..common::Image::default()
                },
            );
        }
    }
}

#[test]
fn every_value_has_its_own_column_in_the_order_taken() {
    let dir = tempfile::tempdir().unwrap();
    studies(
        &dir.path().join("in"),
        &[
            // The file names say the opposite order to the times.
            &[
                ("a", "100300", "3"),
                ("b", "100100", "1"),
                ("c", "100200", "2"),
            ],
            &[("a", "090000", "4")],
            &[("a", "090000", "")],
        ],
    );
    let output = run_in(dir.path(), &[&"in", &"-o", &"out.xlsx"]);
    assert_ok(&output);
    let sheets = workbook(&dir.path().join("out.xlsx"));
    assert_eq!(
        dose_rows(&sheets),
        [vec![gy(1), gy(2), gy(3)], vec![gy(4)], vec![]]
    );
    let archive = &sheets[0].1;
    assert_eq!(archive[0][6], "DOSE DAP (vedi Note)");
    assert_eq!(&archive[1][6..], ["Gy·m² 1", "Gy·m² 2", "Gy·m² 3"]);
    // Nothing was left out, so nothing says so.
    assert!(!notes(&sheets).contains("NON MOSTRATE"), "{sheets:?}");
}

/// The instance number orders images that carry no time.
#[test]
fn without_times_the_instance_number_gives_the_order() {
    let dir = tempfile::tempdir().unwrap();
    for (name, number, dose) in [("a", "10", "3"), ("b", "9", "2"), ("c", "1", "1")] {
        common::write_image(
            &dir.path().join("in").join(name),
            &common::Image {
                instance_number: number,
                dose,
                ..common::Image::default()
            },
        );
    }
    let output = run_in(dir.path(), &[&"in", &"-o", &"out.xlsx"]);
    assert_ok(&output);
    let sheets = workbook(&dir.path().join("out.xlsx"));
    assert_eq!(dose_rows(&sheets), [[gy(1), gy(2), gy(3)]]);
}

#[test]
fn one_exposure_is_listed_once() {
    // (file, time, dose, SOP instance, irradiation event); each case is a study.
    type Case = [(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    )];
    let cases: [(&Case, Vec<String>); 7] = [
        // The same image copied to two places.
        (
            &[("a", "", "1", "1.9.1", ""), ("b/a", "", "1", "1.9.1", "")],
            vec![gy(1)],
        ),
        // A second rendering of one shot.
        (
            &[
                ("a", "101500", "2", "1.9.2", ""),
                ("b", "101500", "2", "1.9.3", ""),
            ],
            vec![gy(2)],
        ),
        // One shot the device marks as one irradiation, however it is timed.
        (
            &[
                ("a", "101500", "3", "", "1.8.1"),
                ("b", "101900", "3", "", "1.8.1"),
            ],
            vec![gy(3)],
        ),
        // Equal doses of different shots are each listed.
        (
            &[
                ("a", "101500", "4", "1.9.4", ""),
                ("b", "101600", "4", "1.9.5", ""),
            ],
            vec![gy(4), gy(4)],
        ),
        // Different doses are never merged, whatever else they share.
        (
            &[("a", "101500", "5", "", ""), ("b", "101500", "6", "", "")],
            vec![gy(5), gy(6)],
        ),
        (
            &[
                ("a", "101500", "7", "", "1.8.2"),
                ("b", "101500", "8", "", "1.8.2"),
            ],
            vec![gy(7), gy(8)],
        ),
        // Nothing tells these two apart, so both are kept.
        (
            &[("a", "", "9", "", ""), ("b", "", "9", "", "")],
            vec![gy(9), gy(9)],
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (study, (images, _)) in cases.iter().enumerate() {
        for (name, time, dose, sop_instance, event) in *images {
            common::write_image(
                &dir.path().join(format!("in/{study}/{name}")),
                &common::Image {
                    study_uid: &format!("1.2.826.0.8.{study}"),
                    date: &format!("2024030{}", study + 1),
                    time,
                    dose,
                    sop_instance,
                    event,
                    ..common::Image::default()
                },
            );
        }
    }
    let output = run_in(dir.path(), &[&"in", &"-o", &"out.xlsx"]);
    assert_ok(&output);
    let sheets = workbook(&dir.path().join("out.xlsx"));
    let expected: Vec<_> = cases.iter().map(|(_, doses)| doses.clone()).collect();
    assert_eq!(dose_rows(&sheets), expected);
}

#[test]
fn a_limit_keeps_the_first_values_and_says_what_it_left_out() {
    let dir = tempfile::tempdir().unwrap();
    studies(
        &dir.path().join("in"),
        &[
            &[
                ("a", "100100", "1"),
                ("b", "100200", "2"),
                ("c", "100300", "3"),
            ],
            &[("a", "090000", "4")],
        ],
    );
    let target = dir.path().join("out.xlsx");
    let export = |limit: &str| {
        let output = run_in(
            dir.path(),
            &[
                &"in",
                &"-o",
                &target,
                &"--dap-values",
                &limit,
                &"--ui-lang=en",
                &"--excel-lang=en",
            ],
        );
        assert_ok(&output);
        (workbook(&target), text(&output.stderr))
    };

    for everything in ["all", "ALL", "3", "50"] {
        let (sheets, stderr) = export(everything);
        assert_eq!(
            dose_rows(&sheets),
            [vec![gy(1), gy(2), gy(3)], vec![gy(4)]],
            "{everything}"
        );
        assert_eq!(sheets[0].1[1].len(), 9, "{everything}: no empty columns");
        assert!(!notes(&sheets).contains("LEFT OUT"), "{everything}");
        assert!(!stderr.contains("more than"), "{everything}: {stderr}");
    }

    let (sheets, stderr) = export("2");
    assert_eq!(dose_rows(&sheets), [vec![gy(1), gy(2)], vec![gy(4)]]);
    assert_eq!(&sheets[0].1[1][6..], ["Gy·m² 1", "Gy·m² 2"]);
    assert_eq!(
        sheets[2].1[1][0],
        "DOSES LEFT OUT: only the first 2 DAP values of each study are shown. Studies with more: 1."
    );
    assert_eq!(fill_in(&target, 3, "A2").as_deref(), Some("FFFFE699"));
    assert!(
        stderr.contains("more than 2 DAP values: 1. Only the first 2"),
        "{stderr}"
    );

    let (sheets, stderr) = export("1");
    assert_eq!(dose_rows(&sheets), [vec![gy(1)], vec![gy(4)]]);
    // One value per study looks like the original sheet.
    assert_eq!(sheets[0].1[0][6], "DAP DOSE (see Notes)");
    assert_eq!(&sheets[0].1[1][6..], ["Gy·m²"]);
    assert!(sheets[2].1[1][0].contains("only the first DAP value of each study"));
    assert!(stderr.contains("more than one DAP value: 1."), "{stderr}");

    for bad in ["0", "-1", "two", ""] {
        let output = run_in(dir.path(), &[&"in", &"--dap-values", &bad]);
        assert_eq!(output.status.code(), Some(2), "{bad:?}");
    }
    let help = run_in(dir.path(), &[&"--help"]);
    assert!(text(&help.stdout).contains("--dap-values <N|all>"));
}

/// Each value is judged on its own.
#[test]
fn only_the_implausible_values_are_highlighted() {
    let dir = tempfile::tempdir().unwrap();
    studies(
        &dir.path().join("in"),
        &[&[
            ("a", "100100", "1"),
            ("b", "100200", "0"),
            ("c", "100300", "3"),
        ]],
    );
    let output = run_in(dir.path(), &[&"in", &"-o", &"out.xlsx", &"--excel-lang=en"]);
    assert_ok(&output);
    let target = dir.path().join("out.xlsx");
    let fills = ["G3", "H3", "I3"].map(|cell| fill_of(&target, cell));
    assert_eq!(fills, [None, Some("FFFFE699".to_string()), None]);
    assert!(notes(&workbook(&target)).contains("to be checked: 1."));
}

/// A unit given on the command line is used for every value, whatever its size.
/// Left out, it is worked out: see also `units.rs`.
#[test]
fn the_dap_unit_decides_the_dose() {
    let dir = tempfile::tempdir().unwrap();
    // The original script took the second of these for Gy·m².
    for (i, dose) in ["1.5", "0.05", "0.000015"].into_iter().enumerate() {
        common::write_image(
            &dir.path().join(format!("in/{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.5.{i}"),
                date: ["20240101", "20240102", "20240103"][i],
                dose,
                ..common::Image::default()
            },
        );
    }
    let amber = Some("FFFFE699".to_string());
    let base = ["in", "--ui-lang=en", "--excel-lang=en", "-o"];

    // One ordinary value among them shows that the standard is followed.
    let target = dir.path().join("automatic.xlsx");
    let output = run_in(
        dir.path(),
        &[&base[0], &base[1], &base[2], &base[3], &target],
    );
    assert_ok(&output);
    let automatic = workbook(&target);
    assert!(notes(&automatic).contains("chosen automatically"));
    assert!(text(&output.stdout).contains("chosen automatically: dGy·cm² for 3 exams"));
    assert!(text(&output.stderr).contains("with an implausible DAP: 1."));

    let target = dir.path().join("standard.xlsx");
    let output = run_in(
        dir.path(),
        &[
            &base[0],
            &base[1],
            &base[2],
            &base[3],
            &target,
            &"--dap-unit",
            &"dgycm2",
        ],
    );
    assert_ok(&output);
    assert_eq!(dose_column(&automatic), dose_column(&workbook(&target)));
    let sheets = workbook(&target);
    assert_eq!(
        dose_column(&sheets),
        ["1.50e-05 Gy.m2", "5.00e-07 Gy.m2", "1.50e-10 Gy.m2"]
    );
    // Only the value that cannot be a dGy·cm² exposure is highlighted.
    let fills = ["G3", "G4", "G5"].map(|cell| fill_of(&target, cell));
    assert_eq!(fills, [None, None, amber.clone()]);
    assert!(notes(&sheets).contains("was read as dGy·cm²"), "{sheets:?}");
    assert!(notes(&sheets).contains("to be checked: 1."), "{sheets:?}");
    assert!(text(&output.stdout).contains("DAP in the files read as dGy·cm²."));
    assert!(text(&output.stderr).contains("implausible read as dGy·cm²: 1."));

    let target = dir.path().join("converted.xlsx");
    let output = run_in(
        dir.path(),
        &[
            &base[0],
            &base[1],
            &base[2],
            &base[3],
            &target,
            &"--dap-unit",
            &"GyM2",
        ],
    );
    assert_ok(&output);
    let sheets = workbook(&target);
    assert_eq!(
        dose_column(&sheets),
        ["1.50e+00 Gy.m2", "5.00e-02 Gy.m2", "1.50e-05 Gy.m2"]
    );
    let fills = ["G3", "G4", "G5"].map(|cell| fill_of(&target, cell));
    assert_eq!(fills, [amber.clone(), amber, None]);
    assert!(
        notes(&sheets).contains("already being in Gy·m²"),
        "{sheets:?}"
    );
    assert!(notes(&sheets).contains("to be checked: 2."), "{sheets:?}");
    assert!(text(&output.stderr).contains("implausible read as Gy·m²: 2."));
}

#[test]
fn an_entrance_dose_is_never_put_in_the_dap_column() {
    let dir = tempfile::tempdir().unwrap();
    let entrance = common::Image {
        dose: "",
        entrance: "0.8",
        ..common::Image::default()
    };
    common::write_image(&dir.path().join("in/a/IM0001"), &entrance);
    // Here only the first image lacks the dose-area product, and the other two
    // disagree about it.
    let second = common::Image {
        study_uid: "1.2.826.0.6.2",
        date: "20240201",
        ..entrance
    };
    common::write_image(&dir.path().join("in/b/IM0001"), &second);
    for (name, dose) in [("IM0002", "2"), ("IM0003", "3")] {
        common::write_image(
            &dir.path().join("in/b").join(name),
            &common::Image {
                dose,
                entrance: "",
                ..second
            },
        );
    }

    let output = run_in(dir.path(), &[&"in", &"--ui-lang=en", &"--excel-lang=en"]);
    assert_ok(&output);
    let sheets = workbook(&dir.path().join("Archivio_Esami_RX.xlsx"));
    assert_eq!(dose_column(&sheets), ["", "2.00e-05 Gy.m2"]);
    assert_eq!(dose_rows(&sheets)[1], ["2.00e-05 Gy.m2", "3.00e-05 Gy.m2"]);
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("Studies with only an entrance dose: 1."),
        "{stderr}"
    );
    let notes = notes(&sheets);
    assert!(notes.contains("left without a dose: 1."), "{notes}");
    assert!(!notes.contains("highlighted"), "{notes}");
}

#[test]
fn italian_is_the_default_for_both() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let output = run_in(dir.path(), &[&"in"]);
    assert_ok(&output);
    assert!(text(&output.stdout).contains("Scansione completata"));
    // The default output name, relative to the working directory.
    let sheets = workbook(&dir.path().join("Archivio_Esami_RX.xlsx"));
    assert_eq!(sheets[0].0, "Archivio Esami RX");
}

#[test]
fn year_filter() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    for (years, rows) in [("2023", 1), ("2024", 2), ("2024,2023", 3), ("1999,2024", 2)] {
        let output = run_in(
            dir.path(),
            &[&"in", &"--year", &years, &"-o", &"y.xlsx", &"--ui-lang=en"],
        );
        assert_ok(&output);
        let sheets = workbook(&dir.path().join("y.xlsx"));
        assert_eq!(archive_types(&sheets).len(), rows, "--year {years}");
        // A year that is not there is named, the others are exported.
        assert_eq!(
            text(&output.stderr).contains("Not found: 1999"),
            years.contains("1999")
        );
    }
}

#[test]
fn never_overwrites_a_dicom_file() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let source = dir.path().join("in/1/IM0001");
    let before = std::fs::read(&source).unwrap();
    let output = run_in(dir.path(), &[&"in", &"-o", &source, &"--ui-lang=en"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("will not be overwritten"));
    assert_eq!(std::fs::read(&source).unwrap(), before);
}

#[test]
fn nothing_is_written_without_studies() {
    let dir = tempfile::tempdir().unwrap();
    common::write_image(
        &dir.path().join("in/ct"),
        &common::Image {
            modality: "CT",
            ..common::Image::default()
        },
    );
    let output = run_in(dir.path(), &[&"in"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stdout).contains("Nessuno studio DICOM valido trovato."));
    assert!(!dir.path().join("Archivio_Esami_RX.xlsx").exists());
}

#[test]
fn errors_and_help_follow_the_interface_language() {
    let dir = tempfile::tempdir().unwrap();
    let missing = run_in(dir.path(), &[&"--ui-lang=en", &"does-not-exist"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(text(&missing.stderr).contains("is not a valid folder"));

    let no_folder = run_in(dir.path(), &[&"--debug"]);
    assert_eq!(no_folder.status.code(), Some(2));
    assert!(text(&no_folder.stderr).contains("Indica la cartella"));

    let bad_language = run_in(dir.path(), &[&".", &"--excel-lang", &"fr"]);
    assert_eq!(bad_language.status.code(), Some(2));

    let italian = run_in(dir.path(), &[&"--help"]);
    assert_ok(&italian);
    assert!(text(&italian.stdout).contains("Lingua del file Excel"));
    let english = run_in(dir.path(), &[&"--help", &"--ui-lang", &"en"]);
    assert_ok(&english);
    assert!(text(&english.stdout).contains("Excel workbook language"));
    for help in [&italian, &english] {
        assert!(text(&help.stdout).contains("--dap-unit <auto|dgycm2|gym2>"));
    }
    let bad_unit = run_in(dir.path(), &[&".", &"--dap-unit", &"mgy"]);
    assert_eq!(bad_unit.status.code(), Some(2));

    let version = run_in(dir.path(), &[&"--version"]);
    assert!(text(&version.stdout).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn debug_output() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let output = run_in(
        dir.path(),
        &[&"in", &"--debug", &"--debug-count", &"2", &"--ui-lang=en"],
    );
    assert_ok(&output);
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("DEBUG – first 2 valid DICOM files"),
        "{stdout}"
    );
    assert!(stdout.contains("File #2: IM0002"), "{stdout}");
    assert!(!stdout.contains("File #3"), "{stdout}");
    // Nothing has decided the unit yet, so both readings are shown.
    assert!(
        stdout.contains("→  dGy·cm²: 1.50e-05 Gy.m2 | Gy·m²: 1.50e+00 Gy.m2"),
        "{stdout}"
    );
    assert!(!stdout.contains("ZZSECRET"), "{stdout}");

    let forced = run_in(
        dir.path(),
        &[
            &"in",
            &"--debug",
            &"--debug-count",
            &"1",
            &"--dap-unit",
            &"gym2",
        ],
    );
    assert_ok(&forced);
    let stdout = text(&forced.stdout);
    assert!(stdout.contains("→  1.50e+00 Gy.m2\n"), "{stdout}");
}

/// A workbook open in another program must not lose the export.
#[cfg(unix)]
#[test]
fn read_only_output_falls_back_to_another_name() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let target = dir.path().join("out.xlsx");
    std::fs::write(&target, "open elsewhere").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o400)).unwrap();
    if std::fs::OpenOptions::new()
        .write(true)
        .open(&target)
        .is_ok()
    {
        eprintln!("skipped: permissions do not apply (running as root)");
        return;
    }

    let output = run_in(dir.path(), &[&"in", &"-o", &"out.xlsx", &"--ui-lang=en"]);
    assert_eq!(output.status.code(), Some(3), "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("locked or open in another program"));
    assert!(text(&output.stdout).contains("Saved to an alternate path"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "open elsewhere");
    let alternate = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("out_"))
        })
        .expect("the alternate file");
    assert_eq!(archive_types(&workbook(&alternate)).len(), 3);
}

/// What Excel does: others may read the workbook, nobody else may write it.
#[cfg(windows)]
#[test]
fn a_workbook_open_in_excel_falls_back_to_another_name() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;

    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let target = dir.path().join("out.xlsx");
    std::fs::write(&target, "open in Excel").unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(FILE_SHARE_READ)
        .open(&target)
        .unwrap();

    let output = run_in(dir.path(), &[&"in", &"-o", &"out.xlsx", &"--ui-lang=en"]);
    assert_eq!(output.status.code(), Some(3), "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("locked or open in another program"));
    assert!(text(&output.stdout).contains("Saved to an alternate path"));
    drop(held);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "open in Excel");
    let alternates = std::fs::read_dir(dir.path())
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            name.to_string_lossy().starts_with("out_")
        })
        .count();
    assert_eq!(alternates, 1);
}

/// Text from files goes into cells: it must not break the workbook or turn
/// into a formula, however long or odd it is.
#[test]
fn hostile_content_still_makes_a_valid_workbook() {
    let dir = tempfile::tempdir().unwrap();
    let long = "A".repeat(40_000);
    let images = [
        ("\u{1}\u{b}TORACE\u{1f}\u{7f}", "=1+1", "nan"),
        (long.as_str(), "20240101", "inf"),
        ("=HYPERLINK(\"http://x\",\"y\")", "@SUM(A1)", "-inf"),
        ("<a b='c'>&]]>\t\r\n", "20240102", "1e999"),
    ];
    for (i, (description, date, dose)) in images.into_iter().enumerate() {
        common::write_image(
            &dir.path().join(format!("in/{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.3.{i}"),
                description,
                date,
                dose,
                ..common::Image::default()
            },
        );
    }

    let output = run_in(dir.path(), &[&"in", &"-o", &"out.xlsx"]);
    assert_ok(&output);
    let mut book: Xlsx<_> = open_workbook(dir.path().join("out.xlsx")).expect("open");
    for name in book.sheet_names() {
        let formulas = book.worksheet_formula(&name).expect("formulas");
        assert_eq!(formulas.used_cells().count(), 0, "{name}");
        let cells = book.worksheet_range(&name).expect("values");
        for (_, _, value) in cells.used_cells() {
            if let Data::String(s) = value {
                assert!(s.chars().count() <= 32_767);
            }
        }
    }
    let sheets = workbook(&dir.path().join("out.xlsx"));
    let archive = &sheets[0].1;
    assert_eq!(archive.len(), 2 + 4, "{archive:?}");
    let all = format!("{archive:?}");
    for expected in ["=1+1", "nan Gy.m2", "inf Gy.m2", "-inf Gy.m2"] {
        assert!(all.contains(expected), "{expected}");
    }
}

#[test]
fn licences_are_carried_inside_the_binary() {
    let dir = tempfile::tempdir().unwrap();
    let output = run_in(dir.path(), &[&"--licenses"]);
    assert_ok(&output);
    let out = text(&output.stdout);
    for expected in [
        "Copyright (c) 2026 Bigm",
        "option-ext 0.2.0",
        "SIL OPEN FONT",
    ] {
        assert!(out.contains(expected), "{expected}");
    }
}

/// `… | head` closes the pipe early; the export must still finish.
#[test]
fn a_closed_output_pipe_does_not_stop_the_export() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    // The reading end is closed before the program starts, so every write fails.
    let closed = || {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        Stdio::from(writer)
    };
    for args in [
        &["in", "-o", "out.xlsx"][..],
        &["in", "--debug"],
        &["--licenses"],
        &["--help"],
    ] {
        let status = Command::new(env!("CARGO_BIN_EXE_dicom_to_excel"))
            .current_dir(dir.path())
            .args(args)
            .stdin(Stdio::null())
            .stdout(closed())
            .stderr(closed())
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}: {status:?}");
    }
    assert!(dir.path().join("out.xlsx").exists());
}

/// The sample studies' days as spreadsheet serial numbers:
/// 15/01/2023, 10/02/2024 and 05/03/2024.
const DAYS: [&str; 3] = ["44941", "45332", "45356"];

/// Whether a cell of the third sheet is stored as a date or as text.
fn daily_cell(path: &Path, row: u32) -> Data {
    let mut book: Xlsx<_> = open_workbook(path).expect("open the workbook");
    let name = book.sheet_names()[2].clone();
    let range = book.worksheet_range(&name).expect("read the sheet");
    range.get_value((row, 0)).cloned().unwrap_or(Data::Empty)
}

/// By day, in `it/it`, `it/en`, `en/it` and `en/en`: one sheet is added, with
/// days down and exam types across, and the other sheets do not change.
#[test]
fn daily_grouping_language_matrix() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in");
    common::sample_tree(&input);

    for ui in &INTERFACES {
        for book in &BOOKS {
            let case = format!("ui={} excel={}", ui.code, book.code);
            let export = |name: &str, period: &[&str]| {
                let target = dir
                    .path()
                    .join(format!("{}-{}-{name}.xlsx", ui.code, book.code));
                let mut args: Vec<&dyn AsRef<OsStr>> = vec![
                    &input,
                    &"-o",
                    &target,
                    &"--ui-lang",
                    &ui.code,
                    &"--excel-lang",
                    &book.code,
                ];
                args.extend(period.iter().map(|a| a as &dyn AsRef<OsStr>));
                let output = run_in(dir.path(), &args);
                assert_ok(&output);
                (target.clone(), text(&output.stdout))
            };
            let (month_file, month_out) = export("default", &[]);
            let (explicit_file, _) = export("month", &["--group-by", "month"]);
            let (day_file, day_out) = export("day", &["--group-by", "DAY"]);

            let months = workbook(&month_file);
            assert_eq!(
                months,
                workbook(&explicit_file),
                "{case}: month is the default"
            );
            let days = workbook(&day_file);
            let names: Vec<&str> = days.iter().map(|(n, _)| n.as_str()).collect();
            let daily_name =
                ["Riepilogo Giornaliero", "Daily Summary"][usize::from(book.code == "en")];
            assert_eq!(
                names,
                [book.sheets[0], book.sheets[1], daily_name, book.sheets[2]],
                "{case}"
            );
            assert_eq!(days[0], months[0], "{case}: the archive changed");
            assert_eq!(days[1], months[1], "{case}: the monthly sheet changed");
            assert_eq!(days[3], months[2], "{case}: the notes changed");

            let daily = &days[2].1;
            let title = ["RIEPILOGO GIORNALIERO ESAMI", "DAILY EXAM SUMMARY"]
                [usize::from(book.code == "en")];
            assert_eq!(daily[0][0], title, "{case}");
            // One study of each type, so the columns are in alphabetical order.
            let mut columns = book.types.to_vec();
            columns.sort_unstable();
            let mut header = vec![book.headers[0]];
            header.extend(&columns);
            header.push(book.total);
            assert_eq!(daily[1], header, "{case}");
            for (i, (serial, exam)) in DAYS.iter().zip(book.types).enumerate() {
                let mut expected = vec![*serial];
                expected.extend(columns.iter().map(|c| if *c == exam { "1" } else { "" }));
                expected.push("1");
                assert_eq!(daily[2 + i], expected, "{case}");
                assert!(
                    matches!(daily_cell(&day_file, 2 + i as u32), Data::DateTime(_)),
                    "{case}: not a real date"
                );
            }
            assert_eq!(daily[5], [book.total, "1", "1", "1", "3"], "{case}");
            // The images of the same days, under the exams.
            assert_eq!(daily.len(), 13, "{case}");
            assert!(daily[6].iter().all(String::is_empty), "{case}");
            assert_eq!(daily[7][0], book.daily_images_title, "{case}");
            assert_eq!(daily[8], daily[1], "{case}: the same columns");
            for (i, (serial, exam)) in DAYS.iter().zip(book.types).enumerate() {
                let pictures = if i == 0 { "2" } else { "1" };
                let mut expected = vec![*serial];
                expected.extend(
                    columns
                        .iter()
                        .map(|c| if *c == exam { pictures } else { "" }),
                );
                expected.push(pictures);
                assert_eq!(daily[9 + i], expected, "{case}");
            }
            let mut totals = vec![book.total];
            totals.extend(
                columns
                    .iter()
                    .map(|c| if *c == book.types[0] { "2" } else { "1" }),
            );
            totals.push("4");
            assert_eq!(daily[12], totals, "{case}");

            // The console follows the interface language.
            let by_day =
                ["Conteggio esami per giorno:", "Exam count by day:"][usize::from(ui.code == "en")];
            assert!(day_out.contains(by_day), "{case}\n{day_out}");
            assert!(!day_out.contains(ui.by_month), "{case}\n{day_out}");
            assert!(month_out.contains(ui.by_month), "{case}");
            assert!(!month_out.contains(by_day), "{case}");
            for (day, exam) in ["15/01/2023", "10/02/2024", "05/03/2024"]
                .into_iter()
                .zip(book.types)
            {
                let line = day_out.lines().find(|l| l.trim_start().starts_with(day));
                let line = line.unwrap_or_else(|| panic!("{case}: no line for {day}\n{day_out}"));
                // Its exams, its images, then what the exams were.
                let pictures = if day == "15/01/2023" { "2" } else { "1" };
                let numbers: Vec<&str> = line.split_whitespace().skip(1).take(2).collect();
                assert_eq!(numbers, ["1", pictures], "{case}: {line}");
                assert!(line.ends_with(&format!("  {exam} 1")), "{case}: {line}");
            }
        }
    }
}

/// Any non-empty StudyDate is accepted by the scan, so the daily sheet has to
/// cope with dates no calendar has, and with ones older than spreadsheets.
#[test]
fn a_date_a_spreadsheet_cannot_hold_stays_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let dates = [
        "20241399", "18990101", "20240229", "20240230", "20230229", "18991231",
    ];
    for (i, date) in dates.into_iter().enumerate() {
        common::write_image(
            &dir.path().join(format!("in/{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.7.{i}"),
                date,
                ..common::Image::default()
            },
        );
    }
    let target = dir.path().join("out.xlsx");
    let output = run_in(dir.path(), &[&"in", &"-o", &target, &"--group-by", &"day"]);
    assert_ok(&output);
    // Chronological: 1899, 1899, 2023, then 2024.
    for (row, text) in [
        (2, "01/01/1899"),
        (3, "31/12/1899"),
        (4, "29/02/2023"),
        (6, "30/02/2024"),
        (7, "99/13/2024"),
    ] {
        assert_eq!(daily_cell(&target, row), Data::String(text.into()), "{row}");
    }
    // The one real date: a leap day.
    assert!(matches!(daily_cell(&target, 5), Data::DateTime(_)));
}

#[test]
fn group_by_is_documented_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    for (ui, words) in [("it", "Riepilogo per month"), ("en", "Summary by month")] {
        let output = run_in(dir.path(), &[&"--ui-lang", &ui, &"--help"]);
        let help = text(&output.stdout);
        assert!(help.contains("--group-by <day|month>"), "{help}");
        assert!(help.contains(words), "{help}");
    }
    let output = run_in(dir.path(), &[&".", &"--group-by", &"week"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).contains("week"));
}

/// The DATA ESAME column of the archive sheet.
fn exported_dates(path: &Path) -> Vec<String> {
    let rows = &workbook(path)[0].1;
    rows.iter().skip(2).map(|row| row[0].clone()).collect()
}

#[test]
fn from_and_to_limit_the_export_by_month_or_day() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let target = dir.path().join("out.xlsx");
    let export = |extra: &[&str]| {
        let _ = std::fs::remove_file(&target);
        let mut args: Vec<&dyn AsRef<OsStr>> = vec![&"in", &"-o", &target, &"--ui-lang", &"en"];
        args.extend(extra.iter().map(|a| a as &dyn AsRef<OsStr>));
        run_in(dir.path(), &args)
    };
    let all = ["15/01/2023", "10/02/2024", "05/03/2024"];
    for (flags, expected, said) in [
        (&[][..], &all[..], None),
        (
            &["--from", "2024-01", "--to", "02/2024"],
            &all[1..2],
            Some("1 study dated: 01/2024 – 02/2024."),
        ),
        (
            &["--from", "10/02/2024", "--to", "2024-03-05"],
            &all[1..],
            Some("2 studies dated: 10/02/2024 – 05/03/2024."),
        ),
        (
            &["--to", "2023-12"],
            &all[..1],
            Some("1 study dated: … – 12/2023."),
        ),
        (
            &["--year", "2024", "--from", "2023-01", "--to", "2024-02"],
            &all[1..2],
            Some("1 study dated: 01/2023 – 02/2024."),
        ),
    ] {
        let output = export(flags);
        assert_ok(&output);
        assert_eq!(exported_dates(&target), expected, "{flags:?}");
        let out = text(&output.stdout);
        match said {
            Some(said) => assert!(out.contains(said), "{flags:?}\n{out}"),
            None => assert!(!out.contains("dated:"), "{out}"),
        }
        assert!(!out.contains("without a usable date"), "{out}");
    }

    // The summaries follow the filter.
    assert_ok(&export(&["--from", "2024-03", "--group-by", "day"]));
    let daily = &workbook(&target)[2].1;
    assert_eq!(
        daily.len(),
        9,
        "two tables of title, header, one day, total"
    );
    assert_eq!(daily[2][0], DAYS[2]);
    assert_eq!(daily[7][0], DAYS[2]);

    // Nothing in the dates: said, and no empty workbook written.
    for flags in [
        &["--from", "2025-01"][..],
        &["--year", "2023", "--from", "2024-01"],
    ] {
        let output = export(flags);
        assert_eq!(output.status.code(), Some(1), "{flags:?}");
        let out = text(&output.stdout);
        assert!(out.contains("No studies left"), "{out}");
        assert!(!target.exists(), "{flags:?}");
    }

    // Mistakes stop before anything is scanned or written.
    for (flags, message) in [
        (&["--from", "2024-02-30"][..], "Not a date: 2024-02-30"),
        (&["--to", "March"], "Not a date: March"),
        (&["--from", "2024-03", "--to", "2024-02"], "after the end"),
    ] {
        let output = export(flags);
        assert_eq!(output.status.code(), Some(2), "{flags:?}");
        let err = text(&output.stderr);
        assert!(err.contains(message), "{flags:?}\n{err}");
        assert!(!text(&output.stdout).contains("in)"), "{flags:?}");
        assert!(!target.exists(), "{flags:?}");
    }
}

#[test]
fn a_date_range_reports_the_studies_it_cannot_place() {
    let dir = tempfile::tempdir().unwrap();
    // A study with no date at all is dropped by the scan; one whose date
    // cannot be read is kept.
    for (i, date) in ["20240115", "UNKNOWN"].into_iter().enumerate() {
        common::write_image(
            &dir.path().join(format!("in/{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.9.{i}"),
                date,
                ..common::Image::default()
            },
        );
    }
    let target = dir.path().join("out.xlsx");
    let output = run_in(dir.path(), &[&"in", &"-o", &target]);
    assert_ok(&output);
    assert_eq!(exported_dates(&target).len(), 2, "kept without a range");

    for (ui, words, noted) in [
        (
            "it",
            "esclusi dall'intervallo: 1",
            "Periodo: da 01/2000 in poi. Esclusi perché la data non è leggibile: 1.",
        ),
        (
            "en",
            "left out by the date range: 1",
            "Dates: from 01/2000 on. Left out because their date cannot be read: 1.",
        ),
    ] {
        let target = dir.path().join(format!("{ui}.xlsx"));
        let output = run_in(
            dir.path(),
            &[
                &"in",
                &"-o",
                &target,
                &"--ui-lang",
                &ui,
                &"--excel-lang",
                &ui,
                &"--from",
                &"2000-01",
            ],
        );
        assert_ok(&output);
        assert_eq!(exported_dates(&target), ["15/01/2024"]);
        let out = text(&output.stdout);
        assert!(out.contains(words), "{out}");
        let notes = notes_of(&target);
        assert!(notes[0].ends_with(noted), "{}", notes[0]);
    }
}

/// The rows of the notes sheet, which is the last one, without its title.
fn notes_of(path: &Path) -> Vec<String> {
    let book = workbook(path);
    let notes = &book.last().unwrap().1;
    notes.iter().skip(1).map(|row| row[0].clone()).collect()
}

#[test]
fn a_filtered_workbook_says_so_and_a_full_one_does_not() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let target = dir.path().join("out.xlsx");
    let export = |extra: &[&str]| {
        let mut args: Vec<&dyn AsRef<OsStr>> = vec![&"in", &"-o", &target];
        args.extend(extra.iter().map(|a| a as &dyn AsRef<OsStr>));
        assert_ok(&run_in(dir.path(), &args));
        notes_of(&target)
    };

    // Everything is in it, however that was asked for.
    let full = export(&[]);
    for flags in [
        &["--from", "2023-01"][..],
        &["--to", "2024-03-05"],
        &["--year", "2023,2024"],
    ] {
        assert_eq!(export(flags), full, "{flags:?}");
    }
    assert!(full.iter().all(|note| !note.contains("FILTRATA")));

    // The third study, of 5 March 2024, has no dose: a note on particular
    // exams is there only while its exams are in the file.
    let no_dose = |note: &String| {
        note.contains("no recorded DAP value") || note.contains("senza alcun valore DAP")
    };
    assert_eq!(full.iter().filter(|note| no_dose(note)).count(), 1);
    let general = |notes: &[String]| notes.iter().filter(|note| !no_dose(note)).count();

    let filtered =
        |kept| format!("FILTERED EXPORT: this file holds only {kept} of the 3 studies found.");
    for (flags, said) in [
        (
            &["--excel-lang", "en", "--year", "2024"][..],
            format!("{} Years: 2024.", filtered(2)),
        ),
        (
            &["--excel-lang", "en", "--from", "2024-01", "--to", "2024-02"],
            format!("{} Dates: from 01/2024 to 02/2024.", filtered(1)),
        ),
        (
            &["--excel-lang", "en", "--from", "10/02/2024"],
            format!("{} Dates: from 10/02/2024 on.", filtered(2)),
        ),
        (
            &["--excel-lang", "en", "--year", "2024", "--to", "2024-02-10"],
            format!("{} Years: 2024. Dates: up to 10/02/2024.", filtered(1)),
        ),
        (
            &["--year", "2024"],
            "ESPORTAZIONE FILTRATA: questo file contiene solo 2 dei 3 studi trovati. Anni: 2024."
                .to_string(),
        ),
        // The note is in the workbook's language, whatever the program speaks.
        (
            &["--ui-lang", "en", "--to", "2023-12"],
            "ESPORTAZIONE FILTRATA: questo file contiene solo 1 dei 3 studi trovati. Periodo: fino a 12/2023."
                .to_string(),
        ),
    ] {
        let notes = export(flags);
        assert_eq!(notes[0], said, "{flags:?}");
        assert_eq!(general(&notes), general(&full) + 1, "{flags:?}: the other notes stay");
        let has_third = ["--year 2024", "--from 10/02/2024"]
            .iter()
            .any(|with| flags.join(" ").ends_with(with));
        assert_eq!(notes.iter().any(no_dose), has_third, "{flags:?}");
    }

    // Highlighted, so that it is not read past.
    // Filtered, the exam with no dose, and the CT file that carries a DAP.
    export(&["--year", "2024"]);
    for cell in ["A2", "A3", "A4"] {
        assert_eq!(
            fill_in(&target, 3, cell).as_deref(),
            Some("FFFFE699"),
            "{cell}"
        );
    }
    assert_eq!(fill_in(&target, 3, "A5"), None, "only the three warnings");
    export(&[]);
    for cell in ["A2", "A3"] {
        assert_eq!(
            fill_in(&target, 3, cell).as_deref(),
            Some("FFFFE699"),
            "{cell}"
        );
    }
    assert_eq!(fill_in(&target, 3, "A4"), None, "only the two warnings");
}

/// Pre-DICOM equipment wrote `YYYY.MM.DD`. The original slices that into a
/// month such as `.0/2024`; here such a study counts in its month.
#[test]
fn old_style_and_unreadable_dates_in_the_monthly_sheet() {
    let dir = tempfile::tempdir().unwrap();
    for (i, date) in ["20240115", "2024.01.16", "2024-02-01", "UNKNOWN"]
        .into_iter()
        .enumerate()
    {
        common::write_image(
            &dir.path().join(format!("in/{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.12.{i}"),
                date,
                ..common::Image::default()
            },
        );
    }
    let target = dir.path().join("out.xlsx");
    let output = run_in(dir.path(), &[&"in", &"-o", &target, &"--ui-lang", &"en"]);
    assert_ok(&output);
    let monthly = &workbook(&target)[1].1;
    assert_eq!(monthly[1][1..], ["01/2024", "02/2024", "??/????", "TOTALE"]);
    assert_eq!(monthly[2][1..], ["2", "1", "1", "4"]);
    let out = text(&output.stdout);
    assert!(out.contains("01/2024") && out.contains("??/????"), "{out}");
    assert!(!out.contains(".0/2024"), "{out}");
}

/// `--exam` keeps only the types named, in either language and any case; the
/// workbook says so, and a name that matches nothing writes nothing.
#[test]
fn exam_types_can_be_chosen_by_name() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let target = dir.path().join("out.xlsx");
    let export = |extra: &[&str]| {
        let _ = std::fs::remove_file(&target);
        let mut args: Vec<&dyn AsRef<OsStr>> = vec![&"in", &"-o", &target];
        args.extend(extra.iter().map(|a| a as &dyn AsRef<OsStr>));
        run_in(dir.path(), &args)
    };
    let types = || archive_types(&workbook(&target));
    // The image table's grand total.
    let images = || {
        workbook(&target)[1]
            .1
            .last()
            .unwrap()
            .last()
            .unwrap()
            .clone()
    };

    // Italian, in any case, with spaces around it.
    let output = export(&["--exam", " rx ginocchio ll "]);
    assert_ok(&output);
    assert_eq!(types(), ["RX GINOCCHIO LL"]);
    assert_eq!(images(), "1");
    let note = &notes_of(&target)[0];
    assert!(note.contains("1 dei 3 studi"), "{note}");
    assert!(
        note.ends_with("Solo questi tipi di esame: RX GINOCCHIO LL."),
        "{note}"
    );
    let out = text(&output.stdout);
    assert!(
        out.contains("→ 1 studio dei tipi: RX GINOCCHIO LL."),
        "{out}"
    );

    // The English name picks the same exam from an Italian workbook, and the
    // other way round; several names add up.
    let output = export(&["--exam", "XR FOOT AP", "--exam", "RX TORACE PA"]);
    assert_ok(&output);
    assert_eq!(types(), ["RX TORACE PA", "RX PIEDE AP"]);
    assert_eq!(images(), "3");
    let output = export(&[
        "--exam",
        "RX PIEDE AP",
        "--excel-lang",
        "en",
        "--ui-lang",
        "en",
    ]);
    assert_ok(&output);
    assert_eq!(types(), ["XR FOOT AP"]);
    let note = &notes_of(&target)[0];
    assert!(
        note.ends_with("Only these exam types: XR FOOT AP."),
        "{note}"
    );

    // Every type named: nothing is left out, so nothing is said.
    let all = [
        "--exam",
        "RX TORACE PA",
        "--exam",
        "RX GINOCCHIO LL",
        "--exam",
        "RX PIEDE AP",
    ];
    assert_ok(&export(&all));
    assert!(!notes_of(&target)[0].contains("FILTRATA"));

    // Together with the years: both are said.
    assert_ok(&export(&["--year", "2024", "--exam", "RX PIEDE AP"]));
    let note = &notes_of(&target)[0];
    assert!(
        note.ends_with("Anni: 2024. Solo questi tipi di esame: RX PIEDE AP."),
        "{note}"
    );

    // Nothing left: said, and no empty workbook.
    let output = export(&["--year", "2024", "--exam", "RX TORACE PA"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!target.exists());

    // A name that is not there stops the export, and lists those that are.
    std::fs::write(&target, "keep me").unwrap();
    let args: [&dyn AsRef<OsStr>; 7] = [
        &"in",
        &"-o",
        &target,
        &"--exam",
        &"RX TORACE PA",
        &"--exam",
        &"RX TORACE",
    ];
    let output = run_in(dir.path(), &args);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep me");
    let err = text(&output.stderr);
    assert!(
        err.contains("Tipo di esame non trovato: RX TORACE."),
        "{err}"
    );
    assert!(
        err.contains("RX PIEDE AP (1)") && err.contains("RX TORACE PA (1)"),
        "{err}"
    );

    let help = text(&run_in(dir.path(), &[&"--help", &"--ui-lang", &"en"]).stdout);
    assert!(help.contains("--exam <NAME>"), "{help}");
}
