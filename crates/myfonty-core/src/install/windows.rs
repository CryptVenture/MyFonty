//! Windows per-user font registration: the only OS-call code of the install feature.
//!
//! Decisions (file names, registry value names) are made by portable code; this layer just writes
//! `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Fonts` and tells running programs. It needs
//! no administrator rights (Windows 10 version 1803 or later). It cannot be run in CI on other
//! platforms; keep it small.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use myfonty_model::{Diagnostic, Error, Result};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{AddFontResourceW, RemoveFontResourceW};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegSetValueExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_FONTCHANGE,
};

use super::platform::Registration;

const FONTS_KEY: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts";

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn win_err(what: &str, code: u32) -> Error {
    Error::Diagnostics(vec![Diagnostic::error(
        "MF134",
        format!(
            "{what} failed (Windows error {code}); close programs that use the font, or sign out and in, and try again"
        ),
    )])
}

/// Open (creating if needed) the per-user Fonts key and run `f` with it.
fn with_key<T>(f: impl FnOnce(HKEY) -> Result<T>) -> Result<T> {
    let mut key: HKEY = std::ptr::null_mut();
    let name = wide(std::ffi::OsStr::new(FONTS_KEY));
    // SAFETY: `name` is NUL-terminated and outlives the call; `key` is a valid out pointer.
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            name.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(win_err("opening the per-user Fonts registry key", rc));
    }
    let r = f(key);
    // SAFETY: `key` was opened above.
    unsafe { RegCloseKey(key) };
    r
}

fn broadcast() {
    // SAFETY: plain message broadcast with a timeout; parameters are unused by WM_FONTCHANGE.
    unsafe {
        let mut out = 0usize;
        SendMessageTimeoutW(
            HWND_BROADCAST as HWND,
            WM_FONTCHANGE,
            0 as WPARAM,
            0 as LPARAM,
            SMTO_ABORTIFHUNG,
            1000,
            &mut out,
        );
    }
}

pub fn register(files: &[Registration]) -> Result<Vec<Diagnostic>> {
    with_key(|key| {
        for f in files {
            let value = wide(std::ffi::OsStr::new(&f.value_name));
            let data = wide(f.path.as_os_str());
            // SAFETY: both buffers are NUL-terminated UTF-16; the byte length includes the terminator.
            let rc = unsafe {
                RegSetValueExW(key, value.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
            };
            if rc != ERROR_SUCCESS {
                return Err(win_err(&format!("registering `{}`", f.value_name), rc));
            }
            // SAFETY: `data` is a NUL-terminated path.
            unsafe { AddFontResourceW(data.as_ptr()) };
        }
        Ok(())
    })?;
    broadcast();
    Ok(Vec::new())
}

pub fn unregister(files: &[Registration]) -> Result<Vec<Diagnostic>> {
    with_key(|key| {
        for f in files {
            let value = wide(std::ffi::OsStr::new(&f.value_name));
            // SAFETY: NUL-terminated value name.
            let rc = unsafe { RegDeleteValueW(key, value.as_ptr()) };
            if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
                return Err(win_err(&format!("removing the registry entry `{}`", f.value_name), rc));
            }
            let data = wide(Path::new(&f.path).as_os_str());
            // SAFETY: `data` is a NUL-terminated path.
            unsafe { RemoveFontResourceW(data.as_ptr()) };
        }
        Ok(())
    })?;
    broadcast();
    Ok(Vec::new())
}
