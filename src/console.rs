/// When compiled with `#![windows_subsystem = "windows"]` (release builds),
/// attach to the parent console so CLI subcommands like `detect` print output
/// cleanly without spawning a console window for the GUI tray mode.
pub fn attach_parent_console_if_needed() {
    #[cfg(all(windows, not(debug_assertions)))]
    unsafe {
        use windows::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
        };
        let has_stdout = GetStdHandle(STD_OUTPUT_HANDLE)
            .map(|h| !h.is_invalid() && !h.0.is_null())
            .unwrap_or(false);
        if !has_stdout {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
