//! Says what went wrong in a plain Windows message box. It works before there is a tray icon or
//! a window, so DoreenOS never quits without a word.

use std::io::ErrorKind;

use doreenos_link::server::LinkError;

/// Why DoreenOS can't start, for people.
pub fn why(error: &anyhow::Error) -> String {
    if let Some(LinkError::Bind { addr, source }) = error.downcast_ref::<LinkError>()
        // Windows says "permission denied" for a port that is kept for something else.
        && matches!(source.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied)
    {
        return format!(
            "Another program is using port {}. Close it, or restart the PC, and start DoreenOS again.",
            addr.port()
        );
    }
    format!("{error:#}")
}

/// Shows `text` and waits until it's closed.
pub fn show(text: &str) {
    tracing::error!("{text}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
        };
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(text), wide("DoreenOS"));
        // SAFETY: both texts end with a zero and live until the box is closed.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }
}

/// Like [`show`], without holding up the app.
pub fn show_aside(text: String) {
    std::thread::spawn(move || show(&text));
}

#[cfg(test)]
mod tests;
