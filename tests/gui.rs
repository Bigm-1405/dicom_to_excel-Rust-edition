//! The window, driven headlessly through its accessibility tree.

mod common;

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use calamine::{Reader, Xlsx, open_workbook};
use dicom_to_excel::cli::GuiOverrides;
use dicom_to_excel::domain::{DapChoice, DapValues};
use dicom_to_excel::gui::{App, ThemeChoice};
use dicom_to_excel::i18n::{ExcelLang, Lang, UiLang};
use dicom_to_excel::summary::Period;
use eframe::egui::{self, Key, Theme, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

type Window = Harness<'static, App>;

/// Run frames until the background work is done.
fn settle(window: &mut Window) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        window.step();
        if !window.state().busy() {
            break;
        }
        assert!(Instant::now() < deadline, "the window stayed busy");
        thread::sleep(Duration::from_millis(2));
    }
    window.run_steps(2);
}

fn open(overrides: GuiOverrides) -> Window {
    // Tall enough that nothing is scrolled out of reach.
    open_sized(overrides, 1700.0)
}

fn open_sized(overrides: GuiOverrides, height: f32) -> Window {
    let mut window = Harness::builder()
        .with_size(egui::vec2(1040.0, height))
        .build_eframe(move |cc| App::new(cc, overrides));
    settle(&mut window);
    window
}

fn click(window: &mut Window, label: &str) {
    window.get_by_label(label).click();
    settle(window);
}

fn shows(window: &Window, text: &str) -> bool {
    window.query_all_by_label_contains(text).next().is_some()
}

fn disabled(window: &Window, label: &str) -> bool {
    window.get_by_label(label).accesskit_node().is_disabled()
}

/// The sample tree, scanned, with the output set to a fresh path.
fn scanned(ui: Lang, excel: Lang) -> (tempfile::TempDir, Window, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let mut window = open(GuiOverrides {
        ui_lang: Some(ui),
        excel_lang: Some(excel),
        folder: Some(dir.path().join("in")),
        ..GuiOverrides::default()
    });
    let target = dir.path().join("out.xlsx");
    window.state_mut().set_output_file(target.clone());
    settle(&mut window);
    (dir, window, target)
}

fn sheet_rows(path: &Path) -> (Vec<String>, usize) {
    let mut book: Xlsx<_> = open_workbook(path).expect("open the workbook");
    let names = book.sheet_names();
    let rows = book.worksheet_range(&names[0]).unwrap().rows().count();
    // Two header rows above the data.
    (names, rows - 2)
}

/// The first note of the workbook: the warning about a filter, if there is one.
fn first_note(path: &Path) -> String {
    let mut book: Xlsx<_> = open_workbook(path).expect("open the workbook");
    let name = book.sheet_names().pop().unwrap();
    let range = book.worksheet_range(&name).unwrap();
    range
        .get_value((1, 0))
        .map(ToString::to_string)
        .unwrap_or_default()
}

/// A dose as its cell shows it.
fn shown(cell: &calamine::Data) -> String {
    match cell {
        calamine::Data::Float(dose) => dicom_to_excel::domain::format_gym2(*dose),
        other => other.to_string(),
    }
}

#[test]
fn a_filtered_export_from_the_window_says_so() {
    let (_dir, mut window, target) = scanned(Lang::En, Lang::En);
    click(&mut window, "Export Excel");
    assert!(!first_note(&target).contains("FILTERED"));

    let filtered =
        |kept| format!("FILTERED EXPORT: this file holds only {kept} of the 3 studies found.");
    click(&mut window, "2023  (1 study)");
    click(&mut window, "Export Excel");
    click(&mut window, "Overwrite");
    assert_eq!(first_note(&target), format!("{} Years: 2024.", filtered(2)));

    pick(&mut window, "To:", "02/2024");
    click(&mut window, "Export Excel");
    click(&mut window, "Overwrite");
    let expected = format!("{} Years: 2024. Dates: up to 02/2024.", filtered(1));
    assert_eq!(first_note(&target), expected);
}

#[test]
fn language_matrix() {
    for ui in [Lang::It, Lang::En] {
        for excel in [Lang::It, Lang::En] {
            let case = format!("ui={ui:?} excel={excel:?}");
            let (_dir, mut window, target) = scanned(ui, excel);
            let t = UiLang(ui);
            for text in [t.card_source(), t.card_years(), t.tab_summary()] {
                assert!(shows(&window, text), "{case}: {text}");
            }
            let other = UiLang(if ui == Lang::It { Lang::En } else { Lang::It });
            assert!(!shows(&window, other.card_years()), "{case}");

            // Exam names in the summary follow the workbook language.
            let exam = match excel {
                Lang::It => "RX TORACE PA",
                Lang::En => "XR CHEST PA",
            };
            assert!(shows(&window, exam), "{case}: {exam}");

            click(&mut window, t.export_excel());
            assert!(shows(&window, &t.saved("", 0)[..5]), "{case}");
            let (sheets, rows) = sheet_rows(&target);
            assert_eq!(sheets[0], ExcelLang(excel).text().sheet_archive, "{case}");
            assert_eq!(sheets[1], ExcelLang(excel).text().sheet_summary, "{case}");
            assert_eq!(sheets[2], ExcelLang(excel).text().sheet_notes, "{case}");
            assert_eq!(rows, 3, "{case}");

            // By day: the heading is in the interface language, the added
            // sheet in the workbook language.
            click(&mut window, t.group_day());
            assert!(shows(&window, t.by_day()), "{case}");
            assert!(!shows(&window, t.by_month()), "{case}");
            assert!(shows(&window, exam), "{case}: {exam}");
            click(&mut window, t.export_excel());
            click(&mut window, t.overwrite());
            let (sheets, rows) = sheet_rows(&target);
            assert_eq!(sheets[2], ExcelLang(excel).text().sheet_daily, "{case}");
            assert_eq!(sheets.len(), 4, "{case}");
            assert_eq!(rows, 3, "{case}");
        }
    }
}

#[test]
fn the_two_language_selectors_are_independent() {
    let mut window = open(GuiOverrides::default());
    // The interface selector is left of the workbook selector.
    let press = |window: &mut Window, label: &str, position: usize| {
        let mut buttons: Vec<_> = window.get_all_by_label(label).collect();
        assert_eq!(buttons.len(), 2);
        buttons.sort_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
        buttons[position].click();
        settle(window);
    };
    let languages = |window: &Window| (window.state().ui_lang().0, window.state().excel_lang().0);
    assert_eq!(languages(&window), (Lang::It, Lang::It), "defaults");
    press(&mut window, "EN", 0);
    assert_eq!(languages(&window), (Lang::En, Lang::It));
    assert!(shows(&window, "Source & Output"));
    press(&mut window, "EN", 1);
    assert_eq!(languages(&window), (Lang::En, Lang::En));
    press(&mut window, "IT", 0);
    assert_eq!(languages(&window), (Lang::It, Lang::En));
    assert!(shows(&window, "Origine e destinazione"));
    press(&mut window, "IT", 1);
    assert_eq!(languages(&window), (Lang::It, Lang::It));
}

#[test]
fn the_dap_unit_selector_changes_what_is_exported() {
    let (_dir, mut window, target) = scanned(Lang::En, Lang::En);
    assert_eq!(window.state().dap_unit(), DapChoice::Auto, "default");
    // The sample doses are 1.5 and 0.5: ordinary for dGy·cm², not for Gy·m².
    assert!(!shows(&window, "implausible"));
    assert!(shows(&window, "Automatic: dGy·cm² for 2 exams"));

    click(&mut window, "Gy·m²");
    assert_eq!(window.state().dap_unit(), DapChoice::GyM2);
    assert!(!shows(&window, "Automatic:"));
    assert!(shows(&window, "implausible read as Gy·m²: 2."));
    click(&mut window, "Export Excel");
    let doses = |path: &Path| {
        let mut book: Xlsx<_> = open_workbook(path).expect("open the workbook");
        let name = book.sheet_names()[0].clone();
        let range = book.worksheet_range(&name).unwrap();
        range
            .rows()
            .skip(2)
            .map(|row| shown(&row[6]))
            .collect::<Vec<_>>()
    };
    assert_eq!(doses(&target), ["1.50e+00 Gy.m2", "5.00e-01 Gy.m2", ""]);

    click(&mut window, "dGy·cm² (standard)");
    assert_eq!(window.state().dap_unit(), DapChoice::DGyCm2);
    assert!(!shows(&window, "implausible read as"));

    click(&mut window, "Automatic");
    assert_eq!(window.state().dap_unit(), DapChoice::Auto);
    assert!(shows(&window, "Automatic: dGy·cm² for 2 exams"));
}

#[test]
fn the_dap_value_field_limits_what_is_exported() {
    let dir = tempfile::tempdir().unwrap();
    for (name, time, dose) in [
        ("a", "100100", "1"),
        ("b", "100200", "2"),
        ("c", "100300", "3"),
    ] {
        let image = common::Image {
            time,
            dose,
            ..common::Image::default()
        };
        common::write_image(&dir.path().join("in").join(name), &image);
    }
    let mut window = open(GuiOverrides {
        ui_lang: Some(Lang::En),
        excel_lang: Some(Lang::En),
        folder: Some(dir.path().join("in")),
        ..GuiOverrides::default()
    });
    let target = dir.path().join("out.xlsx");
    window.state_mut().set_output_file(target.clone());
    settle(&mut window);
    let doses = |path: &Path| {
        let mut book: Xlsx<_> = open_workbook(path).expect("open the workbook");
        let name = book.sheet_names()[0].clone();
        let range = book.worksheet_range(&name).unwrap();
        let row = range.rows().nth(2).unwrap();
        row[6..].iter().map(shown).collect::<Vec<_>>()
    };
    let gy = |n: u32| format!("{n}.00e-05 Gy.m2");
    let export = |window: &mut Window| {
        click(window, "Export Excel");
        if shows(window, "Overwrite") {
            click(window, "Overwrite");
        }
    };
    let field = |window: &Window| {
        window
            .get_by_role_and_label(Role::SpinButton, "DAP values per exam:")
            .accesskit_node()
            .is_disabled()
    };

    // Every value unless asked otherwise, and the number cannot be edited.
    assert_eq!(window.state().dap_values(), DapValues::All);
    assert!(field(&window));
    export(&mut window);
    assert_eq!(doses(&target), [gy(1), gy(2), gy(3)]);

    click(&mut window, "All values");
    assert_eq!(window.state().dap_values(), DapValues::First(1));
    assert!(!field(&window));
    assert!(shows(&window, "Studies with more than one DAP value: 1."));
    export(&mut window);
    assert_eq!(doses(&target), [gy(1)]);
    assert!(first_note(&target).contains("only the first DAP value"));

    window
        .get_by_role_and_label(Role::SpinButton, "DAP values per exam:")
        .click();
    window.run();
    window.event(egui::Event::Text("2".to_string()));
    window.run();
    window.key_press(Key::Enter);
    settle(&mut window);
    assert_eq!(window.state().dap_values(), DapValues::First(2));
    assert!(shows(&window, "Studies with more than 2 DAP values: 1."));
    export(&mut window);
    assert_eq!(doses(&target), [gy(1), gy(2)]);

    click(&mut window, "All values");
    assert_eq!(window.state().dap_values(), DapValues::All);
    assert!(!shows(&window, "Studies with more than"));
    export(&mut window);
    assert_eq!(doses(&target), [gy(1), gy(2), gy(3)]);
    assert!(!first_note(&target).contains("DOSES LEFT OUT"));
}

#[test]
fn the_day_month_toggle_changes_the_summary_and_the_export() {
    let (_dir, mut window, target) = scanned(Lang::En, Lang::En);
    assert_eq!(window.state().group_by(), Period::Month, "default");
    assert!(shows(&window, "Exams per month"));
    assert!(shows(&window, "01/2023"));
    assert!(!shows(&window, "15/01/2023"));

    click(&mut window, "Day");
    assert_eq!(window.state().group_by(), Period::Day);
    assert!(shows(&window, "Exams per day"));
    for day in ["15/01/2023", "10/02/2024", "05/03/2024"] {
        assert!(shows(&window, day), "{day}");
    }
    // The year filter applies to days too.
    click(&mut window, "2023  (1 study)");
    assert!(!shows(&window, "15/01/2023"));
    assert!(shows(&window, "10/02/2024"));
    click(&mut window, "Export Excel");
    assert_eq!(sheet_rows(&target).0[2], "Daily Summary");
    assert_eq!(sheet_rows(&target).1, 2);

    click(&mut window, "Month");
    assert!(shows(&window, "Exams per month"));
    assert!(!shows(&window, "10/02/2024"));
    click(&mut window, "Export Excel");
    click(&mut window, "Overwrite");
    assert_eq!(
        sheet_rows(&target).0,
        ["X-Ray Exam Archive", "Monthly Summary", "Notes"]
    );
}

#[test]
fn theme_toggle() {
    let mut window = open(GuiOverrides::default());
    let before = window.ctx.theme();
    let label = |theme| match theme {
        Theme::Light => UiLang::default().theme_dark(),
        Theme::Dark => UiLang::default().theme_light(),
    };
    click(&mut window, label(before));
    let after = window.ctx.theme();
    assert_ne!(before, after);
    let expected = match after {
        Theme::Light => ThemeChoice::Light,
        Theme::Dark => ThemeChoice::Dark,
    };
    assert_eq!(window.state().theme_choice(), expected);
    click(&mut window, label(after));
    assert_eq!(window.ctx.theme(), before);
}

#[test]
fn about_and_disclaimer_in_both_languages() {
    for lang in [Lang::It, Lang::En] {
        let t = UiLang(lang);
        let mut window = open(GuiOverrides {
            ui_lang: Some(lang),
            ..GuiOverrides::default()
        });
        assert!(!shows(&window, t.disclaimer_1_title()));
        click(&mut window, t.about_button());
        for text in [
            t.disclaimer_1_title(),
            t.disclaimer_1_body(),
            t.disclaimer_2_body(),
            t.disclaimer_3_body(),
            "Bigm",
        ] {
            assert!(shows(&window, text), "{text}");
        }
        window.key_press(Key::Escape);
        settle(&mut window);
        assert!(!shows(&window, t.disclaimer_1_title()));
        // And the Close button.
        click(&mut window, t.about_button());
        click(&mut window, t.close());
        assert!(!shows(&window, t.disclaimer_1_title()));
    }
}

#[test]
fn year_checkboxes_decide_what_is_exported() {
    let (_dir, mut window, target) = scanned(Lang::En, Lang::It);
    assert_eq!(
        window.state().years(),
        [("2023".to_string(), 1), ("2024".to_string(), 2)]
    );

    click(&mut window, "2024  (2 studies)");
    assert!(shows(&window, "1 of 3 studies selected"));
    click(&mut window, "Export Excel");
    assert_eq!(sheet_rows(&target).1, 1);

    click(&mut window, "None");
    assert!(disabled(&window, "Export Excel"));
    assert!(shows(&window, "Select at least one year"));
    click(&mut window, "All");
    assert!(!disabled(&window, "Export Excel"));
}

#[test]
fn an_existing_file_is_only_replaced_after_confirmation() {
    let (_dir, mut window, target) = scanned(Lang::En, Lang::En);
    std::fs::write(&target, "old").unwrap();

    click(&mut window, "Export Excel");
    assert!(shows(&window, "Overwrite it?"));
    click(&mut window, "Cancel");
    assert!(!shows(&window, "Overwrite it?"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");

    click(&mut window, "Export Excel");
    click(&mut window, "Overwrite");
    assert_eq!(sheet_rows(&target).1, 3);
}

#[test]
fn a_changed_folder_must_be_scanned_again() {
    let (dir, mut window, target) = scanned(Lang::En, Lang::It);
    window
        .state_mut()
        .set_source_folder(dir.path().join("elsewhere"));
    settle(&mut window);
    assert!(disabled(&window, "Export Excel"));
    assert!(shows(&window, "Folder changed: scan again"));
    click(&mut window, "Export Excel");
    assert!(!target.exists());

    // Scanning a folder that does not exist is reported, not ignored.
    click(&mut window, "Scan");
    assert!(shows(&window, "is not a valid folder"));

    window.state_mut().set_source_folder(dir.path().join("in"));
    settle(&mut window);
    assert!(!disabled(&window, "Export Excel"));
}

#[test]
fn debug_output_follows_the_interface_language() {
    let (_dir, mut window, _target) = scanned(Lang::It, Lang::It);
    click(&mut window, "Debug");
    click(&mut window, "Scansiona");
    let dump = |window: &Window| {
        window
            .get_all_by_role(Role::MultilineTextInput)
            .find_map(|node| node.value().filter(|v| v.contains("DEBUG")))
            .expect("the debug text")
    };
    assert!(dump(&window).contains("primi 10 file DICOM validi"));
    let mut buttons: Vec<_> = window.get_all_by_label("EN").collect();
    buttons.sort_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    buttons[0].click();
    settle(&mut window);
    assert!(dump(&window).contains("first 10 valid DICOM files"));
    assert!(!dump(&window).contains("ZZSECRET"));
}

/// The fallback for a workbook that is open elsewhere.
#[cfg(unix)]
#[test]
fn a_read_only_target_shows_the_fallback_banner() {
    use std::os::unix::fs::PermissionsExt;

    let (dir, mut window, target) = scanned(Lang::En, Lang::En);
    std::fs::write(&target, "old").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o400)).unwrap();
    if std::fs::OpenOptions::new()
        .write(true)
        .open(&target)
        .is_ok()
    {
        eprintln!("skipped: permissions do not apply (running as root)");
        return;
    }
    click(&mut window, "Export Excel");
    click(&mut window, "Overwrite");
    assert!(shows(&window, "locked or open in another program"));
    assert!(shows(&window, "Saved to an alternate path"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
    let workbooks = std::fs::read_dir(dir.path())
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            name.to_string_lossy().starts_with("out_")
        })
        .count();
    assert_eq!(workbooks, 1);
}

/// A real archive has hundreds of exam types over years of months. Building
/// every cell on every frame made the window crawl, so only visible ones are.
#[test]
fn a_large_summary_table_builds_only_what_is_visible() {
    let dir = tempfile::tempdir().unwrap();
    // 60 exam types over 48 months: 2,880 counts.
    for i in 0..240 {
        common::write_image(
            &dir.path().join(format!("{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.2.{i}"),
                date: &format!("{}{:02}15", 2020 + (i % 48) / 12, i % 12 + 1),
                description: &format!("AREA {:02}", i % 60),
                ..common::Image::default()
            },
        );
    }
    // The real window height: the tables start below the fold.
    let mut window = open_sized(
        GuiOverrides {
            ui_lang: Some(Lang::En),
            folder: Some(dir.path().to_path_buf()),
            ..GuiOverrides::default()
        },
        800.0,
    );
    let built = |window: &Window| window.get_all_by_role(Role::Label).count();
    // Exams and images: two tables of the same shape.
    let names = window.query_all_by_label_contains("RX AREA").count();
    assert!((28..=32).contains(&names), "{names} rows built");
    window.get_by_label("Images per month").scroll_to_me();
    window.run_steps(60);
    assert_eq!(times(&window, "EXAM TYPE"), 2);
    assert_eq!(times(&window, "01/2020"), 2);
    assert_eq!(times(&window, "12/2023"), 0, "the last month is off screen");
    assert!(built(&window) < 1200, "{} labels", built(&window));

    // Scroll the upper one to the far corner: its header and frozen columns
    // stay, and the other table does not move.
    let table = upper(&window, "EXAM TYPE").center();
    // The page itself may scroll on: measured from the table's own title.
    let below = |window: &Window| {
        upper(window, "EXAM TYPE").center() - window.get_by_label("Exams per month").rect().center()
    };
    let held = below(&window);
    window.hover_at(table + egui::vec2(150.0, 60.0));
    window.step();
    window.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(-100_000.0, -100_000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    window.run_steps(60);
    assert_eq!(times(&window, "12/2023"), 1, "the last month");
    assert_eq!(times(&window, "01/2020"), 1);
    for frozen in ["EXAM TYPE", "TOTAL"] {
        // One header per table, and the bottom row is called TOTAL too.
        assert!(times(&window, frozen) >= 2, "{frozen}");
    }
    let moved = below(&window) - held;
    assert!(moved.length() < 1.0, "the header moved by {moved:?}");
    assert!(built(&window) < 1200, "{} labels", built(&window));
}

/// How many widgets read exactly `label`.
fn times(window: &Window, label: &str) -> usize {
    window.query_all_by_label(label).count()
}

/// Where the higher of the widgets reading `label` is.
fn upper(window: &Window, label: &str) -> egui::Rect {
    window
        .query_all_by_label(label)
        .map(|node| node.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect(label)
}

/// Days are rows and exam types columns; neither is laid out off screen.
#[test]
fn a_large_daily_table_builds_only_what_is_visible() {
    let dir = tempfile::tempdir().unwrap();
    // 60 exam types over 240 days: 14,400 counts.
    for i in 0..240 {
        common::write_image(
            &dir.path().join(format!("{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.6.{i}"),
                date: &format!(
                    "{}{:02}{:02}",
                    2020 + i / 120,
                    1 + (i % 120) / 10,
                    1 + i % 10
                ),
                description: &format!("AREA {:02}", i % 60),
                ..common::Image::default()
            },
        );
    }
    let mut window = open_sized(
        GuiOverrides {
            ui_lang: Some(Lang::En),
            group_by: Some(Period::Day),
            folder: Some(dir.path().to_path_buf()),
            ..GuiOverrides::default()
        },
        800.0,
    );
    let built = |window: &Window| window.get_all_by_role(Role::Label).count();
    window.get_by_label("Images per day").scroll_to_me();
    window.run_steps(60);
    assert_eq!(times(&window, "EXAM DATE"), 2);
    assert_eq!(times(&window, "01/01/2020"), 2);
    assert_eq!(times(&window, "RX AREA 00"), 2);
    assert_eq!(
        times(&window, "10/12/2021"),
        0,
        "the last day is off screen"
    );
    assert_eq!(times(&window, "RX AREA 59"), 0, "so is the last type");
    assert!(built(&window) < 1200, "{} labels", built(&window));

    // Scroll to the far corner: the header and the frozen columns stay.
    let table = upper(&window, "EXAM DATE").center();
    // The page itself may scroll on: measured from the table's own title.
    let below = |window: &Window| {
        upper(window, "EXAM DATE").center() - window.get_by_label("Exams per day").rect().center()
    };
    let held = below(&window);
    window.hover_at(table + egui::vec2(150.0, 60.0));
    window.step();
    window.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(-100_000.0, -100_000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    window.run_steps(60);
    assert_eq!(times(&window, "10/12/2021"), 1, "the last day");
    assert_eq!(times(&window, "RX AREA 59"), 1, "the last type");
    assert_eq!(times(&window, "01/01/2020"), 1);
    assert_eq!(times(&window, "RX AREA 00"), 1);
    for frozen in ["EXAM DATE", "TOTAL"] {
        // One header per table, and the bottom row is called TOTAL too.
        assert!(times(&window, frozen) >= 2, "{frozen}");
    }
    let moved = below(&window) - held;
    assert!(moved.length() < 1.0, "the header moved by {moved:?}");
    assert!(built(&window) < 1200, "{} labels", built(&window));
}

/// The logs and debug output sit below the fold; they must still open at a
/// readable height, not collapsed to a couple of lines.
#[test]
fn text_tabs_keep_a_readable_height() {
    let dir = tempfile::tempdir().unwrap();
    common::sample_tree(&dir.path().join("in"));
    let mut window = open_sized(
        GuiOverrides {
            ui_lang: Some(Lang::En),
            folder: Some(dir.path().join("in")),
            ..GuiOverrides::default()
        },
        800.0,
    );
    click(&mut window, "Debug");
    click(&mut window, "Scan");
    click(&mut window, "Debug output");
    // Scroll the page to the bottom, with the pointer over the top cards.
    window.hover_at(egui::pos2(20.0, 100.0));
    window.step();
    window.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -100_000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    window.run_steps(60);
    let visible = window
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.text().contains("IM0001") => {
                Some(s.clip_rect.height())
            }
            _ => None,
        })
        .fold(0.0, f32::max);
    assert!(visible >= 250.0, "only {visible} points visible");
}

#[test]
fn the_about_window_shows_the_licences() {
    let mut window = open_sized(
        GuiOverrides {
            ui_lang: Some(Lang::En),
            ..GuiOverrides::default()
        },
        800.0,
    );
    click(&mut window, "About / Disclaimer");
    let labels = |window: &Window| window.get_all_by_role(Role::Label).count();
    // The header starts below the fold of the dialog.
    window.get_by_label("Licenses").scroll_to_me();
    window.run_steps(60);
    let closed = labels(&window);
    click(&mut window, "Licenses");
    assert!(shows(&window, "Copyright (c) 2026 Bigm"));
    // Only visible lines are built, so their number measures the panel: it
    // must be readable even though it opens below the fold of the dialog.
    let lines = labels(&window) - closed;
    assert!((11..=20).contains(&lines), "{lines} lines built");
}

#[test]
fn smoke_mode_closes_the_window_after_the_scan() {
    let (_dir, mut window, _target) = scanned(Lang::It, Lang::It);
    let closing = |window: &Window| {
        window.output().viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Close)
    };
    assert!(!closing(&window));
    window.state_mut().close_after_frames(3);
    let asked = (0..10).any(|_| {
        window.step();
        closing(&window)
    });
    assert!(asked);
}

/// The number the summary table shows where a row and a column cross. A name
/// that appears twice (`TOTAL`) is the lowest one as a row, and the highest one
/// as a column.
fn table_cell(window: &Window, row: &str, column: &str) -> String {
    let rows = window.get_all_by_label(row).map(|n| n.rect());
    let row = rows.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let columns = window.get_all_by_label(column).map(|n| n.rect());
    let column = columns.min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    // Numbers and column headers are both aligned right in their cells.
    let found: Vec<String> = window
        .get_all_by_role(Role::Label)
        .filter(|node| {
            let rect = node.rect();
            (rect.center().y - row.center().y).abs() < 2.0
                && (rect.right() - column.right()).abs() < 2.0
        })
        .filter_map(|node| node.accesskit_node().value())
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found[0].clone()
}

/// Lopsided on purpose: swapping rows and columns must give other numbers.
#[test]
fn the_summary_table_shows_the_right_numbers_by_month_and_by_day() {
    let dir = tempfile::tempdir().unwrap();
    let studies = [
        ("20240301", "CHEST PA"),
        ("20240301", "CHEST PA"),
        ("20240301", "KNEE LAT"),
        ("20240302", "KNEE LAT"),
        ("20240402", "CHEST PA"),
    ];
    for (i, (date, description)) in studies.into_iter().enumerate() {
        common::write_image(
            &dir.path().join(format!("{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.8.{i}"),
                date,
                description,
                ..common::Image::default()
            },
        );
    }
    let mut window = open(GuiOverrides {
        ui_lang: Some(Lang::En),
        excel_lang: Some(Lang::En),
        folder: Some(dir.path().to_path_buf()),
        ..GuiOverrides::default()
    });
    let check = |window: &Window, expected: &[(&str, &str, &str)]| {
        for (row, column, number) in expected {
            assert_eq!(table_cell(window, row, column), *number, "{row} / {column}");
        }
    };
    check(
        &window,
        &[
            ("XR CHEST PA", "03/2024", "2"),
            ("XR CHEST PA", "04/2024", "1"),
            ("XR KNEE LAT", "03/2024", "2"),
            ("XR KNEE LAT", "04/2024", "0"),
            ("XR CHEST PA", "TOTAL", "3"),
            ("XR KNEE LAT", "TOTAL", "2"),
            ("TOTAL", "03/2024", "4"),
            ("TOTAL", "04/2024", "1"),
            ("TOTAL", "TOTAL", "5"),
        ],
    );
    click(&mut window, "Day");
    check(
        &window,
        &[
            ("01/03/2024", "XR CHEST PA", "2"),
            ("01/03/2024", "XR KNEE LAT", "1"),
            ("02/03/2024", "XR CHEST PA", "0"),
            ("02/03/2024", "XR KNEE LAT", "1"),
            ("02/04/2024", "XR CHEST PA", "1"),
            ("02/04/2024", "XR KNEE LAT", "0"),
            ("01/03/2024", "TOTAL", "3"),
            ("02/03/2024", "TOTAL", "1"),
            ("02/04/2024", "TOTAL", "1"),
            ("TOTAL", "XR CHEST PA", "3"),
            ("TOTAL", "XR KNEE LAT", "2"),
            ("TOTAL", "TOTAL", "5"),
        ],
    );
}

/// Open the From or To list and pick an entry.
fn pick(window: &mut Window, list: &str, entry: &str) {
    window.get_by_role_and_label(Role::ComboBox, list).click();
    window.run();
    window.get_by_role_and_label(Role::Button, entry).click();
    window.run();
}

#[test]
fn from_and_to_limit_what_is_exported_by_month_or_day() {
    let (_dir, mut window, target) = scanned(Lang::En, Lang::En);
    assert!(shows(&window, "3 of 3 studies selected"));

    // Months while the summary is by month.
    pick(&mut window, "From:", "02/2024");
    assert!(shows(&window, "2 of 3 studies selected"));
    assert!(!shows(&window, "01/2023"), "the summary follows");
    click(&mut window, "Export Excel");
    assert_eq!(sheet_rows(&target).1, 2);

    // Switching to days keeps the selection, and offers days.
    click(&mut window, "Day");
    assert!(shows(&window, "2 of 3 studies selected"));
    pick(&mut window, "To:", "10/02/2024");
    assert!(shows(&window, "1 of 3 studies selected"));
    assert!(shows(&window, "10/02/2024"));
    assert!(!shows(&window, "05/03/2024"));
    click(&mut window, "Export Excel");
    click(&mut window, "Overwrite");
    assert_eq!(sheet_rows(&target).1, 1);

    // Back to months: a day bound stays a day bound.
    click(&mut window, "Month");
    assert!(shows(&window, "1 of 3 studies selected"));

    // A start after the end is said, and nothing can be exported.
    pick(&mut window, "From:", "03/2024");
    assert!(shows(&window, "The start date is after the end date."));
    assert!(shows(&window, "0 of 3 studies selected"));
    assert!(shows(&window, "No studies in the chosen dates"));
    let export = window.get_by_label("Export Excel");
    assert!(export.accesskit_node().is_disabled());

    pick(&mut window, "From:", "Any");
    assert!(!shows(&window, "The start date is after the end date."));
    assert!(shows(&window, "2 of 3 studies selected"));

    // Years and dates both apply.
    click(&mut window, "2023  (1 study)");
    assert!(shows(&window, "1 of 3 studies selected"));

    // A new scan starts from everything again.
    click(&mut window, "Scan");
    settle(&mut window);
    assert!(shows(&window, "3 of 3 studies selected"));
}

#[test]
fn undated_studies_left_out_by_a_range_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    // A study with no date at all is dropped by the scan; one whose date
    // cannot be read is kept.
    for (i, date) in ["20240115", "UNKNOWN"].into_iter().enumerate() {
        common::write_image(
            &dir.path().join(format!("{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.10.{i}"),
                date,
                ..common::Image::default()
            },
        );
    }
    let mut window = open(GuiOverrides {
        ui_lang: Some(Lang::En),
        folder: Some(dir.path().to_path_buf()),
        ..GuiOverrides::default()
    });
    let warning = "⚠  Studies without a usable date, left out by the date range: 1";
    assert!(shows(&window, "2 of 2 studies selected"));
    assert!(!shows(&window, warning));
    pick(&mut window, "From:", "01/2024");
    assert!(shows(&window, warning));
    assert!(shows(&window, "1 of 2 studies selected"));
    pick(&mut window, "From:", "Any");
    assert!(!shows(&window, warning));
    assert!(shows(&window, "2 of 2 studies selected"));
}

/// Years of days make a long list; only what is in view is built.
#[test]
fn a_long_list_of_days_builds_only_the_rows_in_view() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..240 {
        common::write_image(
            &dir.path().join(format!("{i}/IM0001")),
            &common::Image {
                study_uid: &format!("1.2.826.0.11.{i}"),
                date: &format!("2024{:02}{:02}", 1 + i / 24, 1 + i % 24),
                ..common::Image::default()
            },
        );
    }
    let mut window = open(GuiOverrides {
        ui_lang: Some(Lang::En),
        group_by: Some(Period::Day),
        folder: Some(dir.path().to_path_buf()),
        ..GuiOverrides::default()
    });
    let buttons = |window: &Window| window.get_all_by_role(Role::Button).count();
    let before = buttons(&window);
    window
        .get_by_role_and_label(Role::ComboBox, "From:")
        .click();
    window.run();
    let added = buttons(&window) - before;
    assert!((2..=20).contains(&added), "{added} rows built for 240 days");
    window
        .get_by_role_and_label(Role::Button, "01/01/2024")
        .click();
    window.run();
    assert!(shows(&window, "240 of 240 studies selected"));
}

/// Replace what is in the search box of the exam list: the one text field with
/// no label of its own.
fn search(window: &mut Window, text: &str) {
    let found = |window: &Window| {
        window
            .get_all_by_role(Role::TextInput)
            .position(|node| node.accesskit_node().label().is_none())
            .expect("the search box")
    };
    let at = found(window);
    window
        .get_all_by_role(Role::TextInput)
        .nth(at)
        .unwrap()
        .focus();
    settle(window);
    window.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    window.step();
    let at = found(window);
    window
        .get_all_by_role(Role::TextInput)
        .nth(at)
        .unwrap()
        .type_text(text);
    settle(window);
}

/// The exam types of the archive sheet and the image table's grand total.
fn exported(path: &Path) -> (Vec<String>, String) {
    let mut book: Xlsx<_> = open_workbook(path).expect("open the workbook");
    let names = book.sheet_names();
    let archive = book.worksheet_range(&names[0]).unwrap();
    let types = archive
        .rows()
        .skip(2)
        .map(|row| row[1].to_string())
        .collect();
    let summary = book.worksheet_range(&names[1]).unwrap();
    let total = summary
        .rows()
        .next_back()
        .unwrap()
        .last()
        .unwrap()
        .to_string();
    (types, total)
}

#[test]
fn exam_types_can_be_ticked_and_searched() {
    let (_dir, mut window, target) = scanned(Lang::En, Lang::En);
    let export = |window: &mut Window| {
        click(window, "Export Excel");
        if shows(window, "Overwrite") {
            click(window, "Overwrite");
        }
    };

    // Everything is ticked after a scan, and the list is closed.
    assert!(!shows(&window, "XR FOOT AP  (1)"));
    assert!(shows(&window, "Images per month"));
    click(&mut window, "Exam types: all (3)");
    window.run_steps(20);

    click(&mut window, "XR FOOT AP  (1)");
    assert!(shows(&window, "Exam types: 2 of 3"));
    export(&mut window);
    let (types, images) = exported(&target);
    assert_eq!(types, ["XR CHEST PA", "XR KNEE LAT"]);
    assert_eq!(images, "3", "the chest exam has two pictures");
    assert!(
        first_note(&target).ends_with("Only these exam types: XR CHEST PA; XR KNEE LAT."),
        "{}",
        first_note(&target)
    );

    // Search, then keep only what it found. The Italian name works too.
    search(&mut window, "ginocchio");
    assert!(!shows(&window, "XR CHEST PA  (1)"));
    click(&mut window, "Only those found (1)");
    assert!(shows(&window, "Exam types: 1 of 3"));
    export(&mut window);
    assert_eq!(exported(&target).0, ["XR KNEE LAT"]);
    search(&mut window, "nothing like this");
    assert!(shows(&window, "No exam type matches."));
    assert!(!shows(&window, "Only those found"));

    click(&mut window, "No exams");
    assert!(shows(&window, "Exam types: 0 of 3"));
    assert!(shows(&window, "No exam type is ticked."));
    assert!(disabled(&window, "Export Excel"));
    click(&mut window, "All exams");
    assert!(shows(&window, "Exam types: all (3)"));

    // A new scan forgets the ticks.
    click(&mut window, "No exams");
    click(&mut window, "Scan");
    assert!(shows(&window, "Exam types: all (3)"));
}
