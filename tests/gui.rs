//! The window, driven headlessly through its accessibility tree.

mod common;

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use calamine::{Reader, Xlsx, open_workbook};
use dicom_to_excel::cli::GuiOverrides;
use dicom_to_excel::domain::DapUnit;
use dicom_to_excel::gui::{App, ThemeChoice};
use dicom_to_excel::i18n::{ExcelLang, Lang, UiLang};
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
    assert_eq!(window.state().dap_unit(), DapUnit::DGyCm2, "default");
    // The sample doses are 1.5 and 0.5: ordinary for dGy·cm², not for Gy·m².
    assert!(!shows(&window, "implausible read as"));

    click(&mut window, "Gy·m²");
    assert_eq!(window.state().dap_unit(), DapUnit::GyM2);
    assert!(shows(&window, "implausible read as Gy·m²: 2."));
    click(&mut window, "Export Excel");
    let doses = |path: &Path| {
        let mut book: Xlsx<_> = open_workbook(path).expect("open the workbook");
        let name = book.sheet_names()[0].clone();
        let range = book.worksheet_range(&name).unwrap();
        range
            .rows()
            .skip(2)
            .map(|row| row[6].to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(doses(&target), ["1.50e+00 Gy.m2", "5.00e-01 Gy.m2", ""]);

    click(&mut window, "dGy·cm² (standard)");
    assert_eq!(window.state().dap_unit(), DapUnit::DGyCm2);
    assert!(!shows(&window, "implausible read as"));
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
    // The real window height: the table starts below the fold.
    let mut window = open_sized(
        GuiOverrides {
            ui_lang: Some(Lang::En),
            folder: Some(dir.path().to_path_buf()),
            ..GuiOverrides::default()
        },
        800.0,
    );
    let built = |window: &Window| window.get_all_by_role(Role::Label).count();
    let names = window.query_all_by_label_contains("RX AREA").count();
    assert!((14..=16).contains(&names), "{names} rows built");
    window.get_by_label("Age groups").scroll_to_me();
    window.run_steps(60);
    assert!(shows(&window, "EXAM TYPE"));
    assert!(shows(&window, "01/2020"));
    assert!(!shows(&window, "12/2023"), "the last month is off screen");
    assert!(built(&window) < 600, "{} labels", built(&window));

    // Scroll to the far corner: the header and the frozen columns stay.
    let table = window.get_by_label("EXAM TYPE").rect().center();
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
    assert!(shows(&window, "12/2023"), "the last month");
    assert!(!shows(&window, "01/2020"));
    for frozen in ["EXAM TYPE", "TOTAL"] {
        assert!(shows(&window, frozen), "{frozen}");
    }
    let moved = window.get_by_label("EXAM TYPE").rect().center() - table;
    assert!(moved.length() < 1.0, "the header moved by {moved:?}");
    assert!(built(&window) < 600, "{} labels", built(&window));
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
