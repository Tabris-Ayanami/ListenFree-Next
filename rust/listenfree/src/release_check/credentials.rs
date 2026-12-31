//! A single app-specific Windows Generic Credential. Never inspect credentials
//! owned by git, gh, the browser or another application.
use super::Failure;
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, ERROR_NOT_FOUND, ERROR_SUCCESS, HWND},
        Security::Credentials::*,
    },
    core::{PCWSTR, PWSTR, w},
};
use zeroize::{Zeroize, Zeroizing};

pub(super) type Token = Zeroizing<String>;
const TARGET: PCWSTR = w!("ListenFreeNext:github:Tabris-Ayanami/ListenFree-Next:updates");
const USER: &str = "ListenFree Next";
const CAPACITY: usize = 240;

fn validate(value: &str) -> Result<Token, Failure> {
    let value = value.trim();
    if value.starts_with("github_pat_")
        && (24..CAPACITY).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        Ok(Zeroizing::new(value.to_owned()))
    } else {
        Err(Failure::AccessRequired)
    }
}

pub(super) fn read() -> Result<Option<Token>, Failure> {
    read_at(TARGET)
}

fn read_at(target: PCWSTR) -> Result<Option<Token>, Failure> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: CredReadW owns a single allocation until CredFree. Copy only
    // the bounded credential blob, never a NUL-terminated adjacent field.
    unsafe {
        if let Err(e) = CredReadW(target, CRED_TYPE_GENERIC, None, &mut raw) {
            return if e.code() == ERROR_NOT_FOUND.to_hresult() {
                Ok(None)
            } else {
                Err(Failure::CredentialStore)
            };
        }
        let entry = &*raw;
        let len = entry.CredentialBlobSize as usize;
        let value = if !entry.CredentialBlob.is_null() && (1..CAPACITY).contains(&len) {
            let bytes = std::slice::from_raw_parts_mut(entry.CredentialBlob, len);
            let result = std::str::from_utf8(bytes)
                .map_err(|_| Failure::AccessRequired)
                .and_then(validate);
            bytes.zeroize();
            result.map(Some)
        } else {
            Err(Failure::AccessRequired)
        };
        CredFree(raw.cast());
        value
    }
}

pub(super) fn save(token: &Token) -> Result<(), Failure> {
    save_at(TARGET, token)
}

fn save_at(target: PCWSTR, token: &Token) -> Result<(), Failure> {
    let mut user: Vec<u16> = USER.encode_utf16().chain([0]).collect();
    let entry = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.0.cast_mut()),
        UserName: PWSTR(user.as_mut_ptr()),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        CredentialBlobSize: token.len() as u32,
        CredentialBlob: token.as_ptr().cast_mut(),
        ..Default::default()
    };
    // SAFETY: CredWriteW copies the pointed-to fields synchronously.
    unsafe { CredWriteW(&entry, 0) }.map_err(|_| Failure::CredentialStore)
}

pub(super) fn prompt(owner: isize, chinese: bool) -> Result<Token, Failure> {
    let info = CREDUI_INFOW {
        cbSize: size_of::<CREDUI_INFOW>() as u32,
        hwndParent: HWND(owner as *mut _),
        pszCaptionText: w!("ListenFree Next · GitHub"),
        pszMessageText: if chinese {
            w!(
                "在密码栏粘贴仅限 Tabris-Ayanami/ListenFree-Next 的细粒度令牌（Contents 只读）。验证后保存到本机 Windows 凭据管理器。请勿输入 GitHub 密码。"
            )
        } else {
            w!(
                "Paste a fine-grained token for Tabris-Ayanami/ListenFree-Next (Contents read-only) in the password field. After verification it is saved to Windows Credential Manager on this PC. Do not enter your GitHub password."
            )
        },
        ..Default::default()
    };
    let mut user = [0u16; CREDUI_MAX_USERNAME_LENGTH as usize + 1];
    for (dst, src) in user.iter_mut().zip(USER.encode_utf16()) {
        *dst = src;
    }
    let mut password = Zeroizing::new([0u16; CAPACITY]);
    // SAFETY: Windows is given fixed buffers with their exact bounds. The
    // system prompt may not persist anything before our API validation.
    let status = unsafe {
        CredUIPromptForCredentialsW(
            Some(&info),
            TARGET,
            None,
            0,
            &mut user,
            &mut password[..],
            None,
            CREDUI_FLAGS_GENERIC_CREDENTIALS
                | CREDUI_FLAGS_ALWAYS_SHOW_UI
                | CREDUI_FLAGS_DO_NOT_PERSIST
                | CREDUI_FLAGS_KEEP_USERNAME,
        )
    };
    match status {
        ERROR_SUCCESS => {
            let n = password.iter().position(|v| *v == 0).unwrap_or(CAPACITY);
            let input = Zeroizing::new(
                String::from_utf16(&password[..n]).map_err(|_| Failure::AccessRequired)?,
            );
            validate(&input)
        }
        ERROR_CANCELLED => Err(Failure::Cancelled),
        _ => Err(Failure::CredentialStore),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes then removes one synthetic credential under a fresh test name"]
    fn windows_credential_roundtrip() {
        let key = windows::core::HSTRING::from(format!(
            "ListenFreeNext-test-{:016x}",
            rand::random::<u64>()
        ));
        let target = PCWSTR(key.as_ptr());
        assert!(read_at(target).unwrap().is_none());
        let token = validate("github_pat_synthetic_test_only").unwrap();
        save_at(target, &token).unwrap();
        let value = read_at(target);
        unsafe { CredDeleteW(target, CRED_TYPE_GENERIC, None) }.unwrap();
        assert!(value.unwrap().is_some_and(|s| s.as_str() == token.as_str()));
        assert!(read_at(target).unwrap().is_none());
    }

    #[test]
    fn reject_passwords_and_classic_tokens_before_network_access() {
        for s in [
            "",
            "plain password",
            "ghp_dummy12345678901234567890",
            "github_pat_in\nvalid_value",
        ] {
            assert!(validate(s).is_err());
        }
        assert!(validate(" github_pat_test_only_0123456789 ").is_ok());
    }
}
