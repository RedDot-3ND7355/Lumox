//! When Lumox stops unexpectedly, leave a note saying why: Rust panics and
//! Windows crashes (access violations and the like) are written to
//! `crash.log` in the profile's data folder (%LOCALAPPDATA%\Lumox, or its
//! folder under `profiles\`), and a message
//! box says where it is.

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

static LOG: OnceLock<PathBuf> = OnceLock::new();

fn path() -> Option<&'static PathBuf> {
    LOG.get()
}

fn write(text: &str) {
    if let Some(path) = path() {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(f, "[{now}] {text}");
        }
    }
}

/// Add a line to the log (for how Lumox came to close).
pub fn note(text: &str) {
    write(text);
}

fn message_box(text: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let wide = |s: &str| {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let (t, c) = (wide(text), wide("Lumox stopped"));
        // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                t.as_ptr(),
                c.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// Keep the log in this window's profile folder (once the profile is known),
/// so a profile's crashes and closes stay with that profile.
pub fn use_folder(dir: Option<PathBuf>) {
    let Some(dir) = dir else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("crash.log");
    // Keep the log small: start fresh when it's grown past 256 KB.
    if std::fs::metadata(&file)
        .map(|m| m.len() > 256 * 1024)
        .unwrap_or(false)
    {
        let _ = std::fs::remove_file(&file);
    }
    let _ = LOG.set(file);
    write(&format!("Lumox {} started", env!("CARGO_PKG_VERSION")));
}

/// Catch panics and Windows crashes (the log file is chosen by `use_folder`).
pub fn install() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let text = format!(
            "PANIC in thread '{}': {info}\n{}",
            thread.name().unwrap_or("?"),
            std::backtrace::Backtrace::force_capture()
        );
        write(&text);
        default(info);
        if thread.name() == Some("main") {
            message_box(&format!(
                "Lumox hit an error and has to close.\n\n{info}\n\nDetails were saved to {}",
                path().map(|p| p.display().to_string()).unwrap_or_default()
            ));
        }
    }));

    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            SetUnhandledExceptionFilter, EXCEPTION_POINTERS,
        };
        unsafe extern "system" fn on_crash(info: *const EXCEPTION_POINTERS) -> i32 {
            // SAFETY: Windows passes a valid EXCEPTION_POINTERS to the filter.
            let (code, addr) = unsafe {
                let record = (*info).ExceptionRecord;
                if record.is_null() {
                    (0, 0)
                } else {
                    (
                        (*record).ExceptionCode as u32,
                        (*record).ExceptionAddress as usize,
                    )
                }
            };
            let text = format!(
                "WINDOWS CRASH: exception 0x{code:08x} at 0x{addr:x}\n{}",
                std::backtrace::Backtrace::force_capture()
            );
            write(&text);
            message_box(&format!(
                "Lumox crashed (Windows exception 0x{code:08x}).\n\nDetails were saved to {}",
                path().map(|p| p.display().to_string()).unwrap_or_default()
            ));
            0 // EXCEPTION_CONTINUE_SEARCH: let Windows finish the crash.
        }
        // SAFETY: installs a process-wide filter function with the right signature.
        unsafe {
            SetUnhandledExceptionFilter(Some(on_crash));
        }
    }
}
