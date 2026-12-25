//! Small operating-system specifics.

use std::io;
use std::path::Path;
use std::process::Command;
use std::thread;

#[cfg(windows)]
unsafe extern "system" {
    fn GetConsoleProcessList(process_list: *mut u32, process_count: u32) -> u32;
    fn FreeConsole() -> i32;
}

/// Windows: true when no console is attached, or this process is the only one
/// using it (it was started from Explorer rather than from a shell).
pub fn console_is_ours() -> bool {
    #[cfg(windows)]
    {
        let mut ids = [0u32; 2];
        // SAFETY: the buffer and its length match.
        let attached = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) };
        attached <= 1
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Close the console window Windows opened for a double-clicked program.
/// Windows 11 24H2 never opens one thanks to the application manifest.
pub fn release_own_console() {
    #[cfg(windows)]
    if console_is_ours() {
        // SAFETY: no arguments; failing when there is no console is harmless.
        unsafe { FreeConsole() };
    }
}

/// Show a file (or folder) in the system file manager.
pub fn reveal_in_file_manager(path: &Path) -> io::Result<()> {
    let path = std::path::absolute(path)?;
    let folder = if path.is_dir() {
        path.as_path()
    } else {
        path.parent().unwrap_or(&path)
    };
    if !folder.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            folder.display().to_string(),
        ));
    }

    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("explorer");
        // Explorer splits an unquoted argument at commas, and Rust only
        // quotes arguments that hold spaces. Windows paths cannot contain
        // quotes, so quoting by hand is safe.
        if path.is_file() {
            command.raw_arg(format!("/select,\"{}\"", path.display()));
        } else {
            command.raw_arg(format!("\"{}\"", folder.display()));
        }
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        if path.is_file() {
            command.arg("-R").arg(&path);
        } else {
            command.arg(folder);
        }
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(folder);
        command
    };

    let mut child = command.spawn()?;
    // Reap the child so it does not linger as a zombie.
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
