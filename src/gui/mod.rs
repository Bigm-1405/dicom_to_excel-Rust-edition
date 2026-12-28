//! Graphical interface: one window.

mod about;
mod app;
mod table;
mod theme;
mod worker;

use std::any::Any;
use std::io::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

use eframe::egui;

pub use app::{App, Settings};
pub use theme::ThemeChoice;

use crate::cli::GuiOverrides;

/// Window class / Wayland app id, settings folder and `.desktop` file name.
pub const APP_ID: &str = "dicom_to_excel";
const TITLE: &str = "DICOM → Excel";
/// Set by the release smoke test: draw a few frames, then quit. Start-up
/// errors are only printed, so nothing waits for someone to close a dialog.
const SMOKE_TEST_VAR: &str = "DICOM_TO_EXCEL_SMOKE_TEST";

fn window_icon() -> egui::IconData {
    // macOS shows the icon of the .app bundle; an empty value keeps it.
    if cfg!(target_os = "macos") {
        return egui::IconData::default();
    }
    eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png")).unwrap_or_default()
}

pub fn run(overrides: GuiOverrides) -> ExitCode {
    let smoke_test = std::env::var_os(SMOKE_TEST_VAR).is_some();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_app_id(APP_ID)
            .with_inner_size([1040.0, 800.0])
            .with_min_inner_size([860.0, 560.0])
            .with_icon(window_icon()),
        ..Default::default()
    };
    // A library missing on the system makes the window toolkit panic rather
    // than fail. So would an error of ours while the window is open. Either way
    // someone who double-clicked the program must see the message.
    let result = catch_unwind(AssertUnwindSafe(|| {
        eframe::run_native(
            APP_ID,
            options,
            Box::new(move |cc| {
                let mut app = App::new(cc, overrides);
                if smoke_test {
                    app.close_after_frames(10);
                }
                Ok(Box::new(app))
            }),
        )
        .map_err(|error| error.to_string())
    }))
    .unwrap_or_else(|panic| Err(panic_text(panic.as_ref())));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Not `eprintln!`, which panics when nobody is reading.
            let _ = writeln!(std::io::stderr(), "{error}");
            // A double-clicked program has no console to print to.
            if !smoke_test {
                rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Error)
                    .set_title(TITLE)
                    .set_description(error)
                    .show();
            }
            ExitCode::FAILURE
        }
    }
}

/// The message of a panic, as `panic!`, `expect` and the like give it.
fn panic_text(panic: &(dyn Any + Send)) -> String {
    match (panic.downcast_ref::<String>(), panic.downcast_ref::<&str>()) {
        (Some(text), _) => text.clone(),
        (None, Some(text)) => (*text).to_string(),
        (None, None) => "unexpected error".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::panic_text;

    #[test]
    fn a_panic_keeps_its_message() {
        let library = "libxkbcommon-x11.so";
        for panic in [
            std::panic::catch_unwind(|| panic!("Library {library} could not be loaded.")),
            std::panic::catch_unwind(|| panic!("Library libxkbcommon-x11.so could not be loaded.")),
        ] {
            let panic = panic.unwrap_err();
            let text = panic_text(panic.as_ref());
            assert_eq!(text, "Library libxkbcommon-x11.so could not be loaded.");
        }
    }
}
