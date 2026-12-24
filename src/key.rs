//! The DeepInfra key, in the app's own folder. Windows encrypts it so only this person, on this PC, can read it back.

use std::path::Path;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() }
}

/// Copies what Windows returned and frees it.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: Windows filled the blob, and it is freed once.
    unsafe {
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        v
    }
}

pub fn save(path: &Path, key: &str) -> Result<(), String> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input outlives the call.
    let locked = unsafe {
        CryptProtectData(&blob(key.as_bytes()), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).map_err(|e| e.message())?;
        take(out)
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, locked).map_err(|e| e.to_string())
}

/// None if there is no key yet, or if it was locked by someone else or on another PC.
pub fn load(path: &Path) -> Option<String> {
    let locked = std::fs::read(path).ok()?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input outlives the call.
    let open = unsafe {
        CryptUnprotectData(&blob(&locked), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        take(out)
    };
    String::from_utf8(open).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_comes_back_and_is_not_readable_on_disk() {
        let path = std::env::temp_dir().join(format!("cue-key-test-{}", std::process::id()));
        save(&path, "made-up-key-123").unwrap();
        let on_disk = std::fs::read(&path).unwrap();
        let back = load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(back.as_deref(), Some("made-up-key-123"));
        assert!(!on_disk.windows(6).any(|w| w == b"made-u"));
        assert_eq!(load(&path), None);
    }
}
