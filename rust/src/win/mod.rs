//! Everything that talks to Windows.

pub mod app;
pub mod canvas;
pub mod hook;
pub mod input;
pub mod sound;
pub mod system;
pub mod tray;

/// NUL-terminated UTF-16.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
