// external crates
#[cfg(windows)]
use windows_sys::Win32::System::Console::{
    GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
    STD_OUTPUT_HANDLE,
};

pub enum Colors {
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
}

pub fn format_info(text: &str) -> String {
    format!("{}{}", color("==> ", Colors::Green), text)
}

/// Green is Miru green (#059669) as bold truecolor to match the CLI; the others are basic ANSI.
pub fn color(text: &str, color: Colors) -> String {
    let params = match color {
        Colors::Red => "31",
        Colors::Green => "1;38;2;5;150;105",
        Colors::Yellow => "33",
        Colors::Blue => "34",
        Colors::Magenta => "35",
        Colors::Cyan => "36",
        Colors::White => "37",
    };
    format!("\x1b[{params}m{text}\x1b[0m")
}

/// Best effort: a no-op without a console, and never fails startup.
#[cfg(windows)]
pub fn enable_ansi() {
    // SAFETY: standard Win32 console FFI. An absent or invalid handle makes
    // GetConsoleMode return 0 (FALSE), so SetConsoleMode is never reached.
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode: u32 = 0;
        if GetConsoleMode(handle, &mut mode) == 0 {
            return;
        }
        let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
    }
}

/// Non-Windows platforms already honor ANSI SGR sequences.
#[cfg(not(windows))]
pub fn enable_ansi() {}

#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
