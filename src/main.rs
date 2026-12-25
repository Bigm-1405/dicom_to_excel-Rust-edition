//! One executable: graphical without arguments, command line with them.

use std::process::ExitCode;

use dicom_to_excel::cli::{self, Launch};
use dicom_to_excel::{gui, platform};

fn main() -> ExitCode {
    match cli::parse(std::env::args_os().collect()) {
        Launch::Cli(args) => cli::run(*args),
        Launch::Exit(code) => ExitCode::from(code),
        Launch::Gui(overrides) => {
            platform::release_own_console();
            gui::run(overrides)
        }
    }
}
