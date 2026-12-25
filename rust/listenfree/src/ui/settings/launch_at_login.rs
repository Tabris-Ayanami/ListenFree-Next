//! Original SettingsPage.qml's app.launchAtLogin, implemented as a
//! per-user Windows Run registration (legacy platform_settings.cpp:240-255).
//! A distinct product value name leaves the existing ListenFree installation
//! alone. Never write on startup, restore/import, probe, or render; only the
//! settings row's explicit user toggle invokes set_enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Registration {
    Absent,
    Registered,
    OtherInstallation,
    Unavailable,
}

#[cfg(any(test, windows))]
fn command_from_path(path: &[u16]) -> Option<Vec<u16>> {
    // Windows Run command lines must be at most 260 UTF-16 units.
    // Accept a local absolute drive path only, with no arguments or shell.
    // current_exe can be returned in the verbatim local-drive form.
    let path = path.strip_prefix(&[92, 92, 63, 92]).unwrap_or(path);
    if path.len() < 8 || path.len() + 2 > 260
        || !matches!(path[0], 65..=90 | 97..=122)
        || path[1..3] != [58, 92]
        || path.iter().any(|&c| c < 32 || c == 34)
        || !String::from_utf16_lossy(path).to_ascii_lowercase().ends_with(".exe")
    {
        return None;
    }
    let mut result = Vec::with_capacity(path.len() + 3);
    result.push(34);
    result.extend_from_slice(path);
    result.push(34);
    result.push(0);
    Some(result)
}

#[cfg(any(test, windows))]
fn classify(actual: Option<&[u16]>, expected: &[u16]) -> Registration {
    match actual {
        None => Registration::Absent,
        Some(value) if value == expected => Registration::Registered,
        Some(_) => Registration::OtherInstallation,
    }
}

// Mutations are idempotent; an unexpected value is NEVER overwritten or
// removed by this app. No state of Windows StartupApproved/policies is changed.
#[cfg(any(test, windows))]
fn mutation(state: Registration, want: bool) -> Option<bool> {
    match (state, want) {
        (Registration::Absent, true) => Some(true),
        (Registration::Registered, false) => Some(false),
        _ => None,
    }
}

#[cfg(windows)]
mod platform {
    use super::{Registration, classify, command_from_path, mutation};
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
            System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RRF_NOEXPAND,
                RegGetValueW, RegSetKeyValueW, RegDeleteKeyValueW},
        },
        core::{PCWSTR, w},
    };
    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const NAME: PCWSTR = w!("ListenFreeNext");

    fn expected() -> Option<Vec<u16>> {
        let path = std::env::current_exe().ok()?;
        let encoded = path.as_os_str().encode_wide().collect::<Vec<_>>();
        command_from_path(&encoded)
    }

    fn actual(expected: &[u16]) -> Registration {
        // Only our exact value is read. A malformed type/oversized value or
        // a read error is fail-closed, and its contents never escape this module.
        let mut data = [0u16; 261];
        let mut size = (data.len() * 2) as u32;
        let result = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ | RRF_NOEXPAND,
                None, Some(data.as_mut_ptr().cast()), Some(&mut size))
        };
        if result == ERROR_FILE_NOT_FOUND || result == ERROR_PATH_NOT_FOUND {
            return classify(None, expected);
        }
        if result != ERROR_SUCCESS || size % 2 != 0 || size == 0
            || size as usize > data.len() * 2
        {
            return Registration::Unavailable;
        }
        classify(Some(&data[..size as usize / 2]), expected)
    }

    pub(super) fn read() -> Registration {
        expected().map_or(Registration::Unavailable, |cmd| actual(&cmd))
    }

    pub(super) fn set_enabled(want: bool) -> Result<Registration, Registration> {
        let cmd = expected().ok_or(Registration::Unavailable)?;
        let state = actual(&cmd); // recheck before any write
        if state == if want { Registration::Registered } else { Registration::Absent } {
            return Ok(state);
        }
        let action = mutation(state, want).ok_or(state)?;
        let result = unsafe {
            if action {
                RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0,
                    Some(cmd.as_ptr().cast()), (cmd.len() * 2) as u32)
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
            }
        };
        let after = actual(&cmd);
        if result == ERROR_SUCCESS
            && after == if want { Registration::Registered } else { Registration::Absent }
        {
            Ok(after)
        } else {
            Err(after)
        }
    }
}

pub(super) fn read() -> Registration {
    #[cfg(windows)]
    { platform::read() }
    #[cfg(not(windows))]
    { Registration::Unavailable }
}
pub(super) fn set_enabled(want: bool) -> Result<Registration, Registration> {
    #[cfg(windows)]
    { platform::set_enabled(want) }
    #[cfg(not(windows))]
    { let _ = want; Err(Registration::Unavailable) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn encode(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
    #[test]
    fn quoted_local_unicode_path_without_arguments() {
        let path = encode(r"C:\Program Files\音乐\ListenFreeNext.exe");
        let expected = command_from_path(&path).unwrap();
        assert_eq!(expected, encode("\"C:\\Program Files\\音乐\\ListenFreeNext.exe\"\0"));
        assert_eq!(command_from_path(&encode(r"\\?\C:\Program Files\音乐\ListenFreeNext.exe")), Some(expected));
        assert!(command_from_path(&encode(r#"C:\a\"bad.exe"#)).is_none());
        assert!(command_from_path(&encode(r"\\server\share\a.exe")).is_none());
        assert!(command_from_path(&encode(r"C:relative.exe")).is_none());
        assert!(command_from_path(&encode(r"C:\a.exe -argument")).is_none());
        assert!(command_from_path(&encode(&format!("C:\\{}.exe","a".repeat(255)))).is_none());
    }
    #[test]
    fn only_exact_owned_entry_can_be_removed_and_absent_can_be_added() {
        let expected = command_from_path(&encode(r"C:\A\ListenFreeNext.exe")).unwrap();
        let other = command_from_path(&encode(r"C:\B\ListenFreeNext.exe")).unwrap();
        assert_eq!(classify(None, &expected), Registration::Absent);
        assert_eq!(classify(Some(&expected), &expected), Registration::Registered);
        assert_eq!(classify(Some(&other), &expected), Registration::OtherInstallation);
        assert_eq!(classify(Some(&expected[..expected.len()-1]), &expected), Registration::OtherInstallation);
        assert_eq!(mutation(Registration::Absent,true),Some(true));
        assert_eq!(mutation(Registration::Registered,false),Some(false));
        for state in [Registration::OtherInstallation, Registration::Unavailable] {
            assert_eq!(mutation(state,true),None);
            assert_eq!(mutation(state,false),None);
        }
        assert_eq!(mutation(Registration::Registered,true),None);
        assert_eq!(mutation(Registration::Absent,false),None);
    }
    #[cfg(not(windows))]
    #[test]
    fn linux_cannot_claim_or_write_windows_startup() {
        assert_eq!(read(), Registration::Unavailable);
        assert_eq!(set_enabled(true), Err(Registration::Unavailable));
        assert_eq!(set_enabled(false), Err(Registration::Unavailable));
    }
}
