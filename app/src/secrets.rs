//! Where the API key and the optional cookie live.
//!
//! On Windows they go into Windows Credential Manager (Control Panel >
//! Credential Manager > Windows Credentials, entries named
//! `AnimationSpoofer:api-key` and `AnimationSpoofer:cookie`). Nothing secret is
//! ever written next to the exe or into config.json.

use std::collections::HashMap;
use std::sync::Mutex;

pub const API_KEY: &str = "api-key";
pub const COOKIE: &str = "cookie";

pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Option<String>;
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

/// In-memory store, used by tests (and as a stand-in on non-Windows builds).
#[cfg_attr(windows, allow(dead_code))]
#[derive(Default)]
pub struct MemoryStore {
    map: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> Option<String> {
        self.map.lock().unwrap().get(name).cloned()
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.map.lock().unwrap().insert(name.to_string(), value.to_string());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.map.lock().unwrap().remove(name);
        Ok(())
    }
}

#[cfg(windows)]
pub use win::CredentialManager;

#[cfg(windows)]
mod win {
    use super::SecretStore;
    use std::ptr;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND, FILETIME};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    /// Windows Credential Manager, generic credentials under `<prefix>:<name>`.
    pub struct CredentialManager {
        prefix: String,
    }

    impl CredentialManager {
        pub fn new(prefix: &str) -> Self {
            Self { prefix: prefix.to_string() }
        }
        fn target(&self, name: &str) -> Vec<u16> {
            format!("{}:{}", self.prefix, name)
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect()
        }
    }

    impl SecretStore for CredentialManager {
        fn get(&self, name: &str) -> Option<String> {
            let target = self.target(name);
            let mut cred: *mut CREDENTIALW = ptr::null_mut();
            // SAFETY: target is NUL-terminated UTF-16; cred is freed with CredFree.
            unsafe {
                if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) == 0 {
                    return None;
                }
                let c = &*cred;
                let bytes =
                    std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)
                        .to_vec();
                CredFree(cred as *const _);
                String::from_utf8(bytes).ok()
            }
        }

        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            let target = self.target(name);
            let user: Vec<u16> = "AnimationSpoofer".encode_utf16().chain(std::iter::once(0)).collect();
            let mut blob = value.as_bytes().to_vec();
            if blob.len() > 5 * 512 {
                return Err("value is too long to store".into());
            }
            let cred = CREDENTIALW {
                Flags: 0,
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_ptr() as *mut u16,
                Comment: ptr::null_mut(),
                LastWritten: FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount: 0,
                Attributes: ptr::null_mut(),
                TargetAlias: ptr::null_mut(),
                UserName: user.as_ptr() as *mut u16,
            };
            // SAFETY: every pointer in `cred` outlives the call.
            let ok = unsafe { CredWriteW(&cred, 0) };
            if ok == 0 {
                return Err(format!("Credential Manager refused the write (error {})", unsafe {
                    GetLastError()
                }));
            }
            Ok(())
        }

        fn delete(&self, name: &str) -> Result<(), String> {
            let target = self.target(name);
            // SAFETY: target is NUL-terminated UTF-16.
            unsafe {
                if CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) == 0 {
                    let err = GetLastError();
                    if err != ERROR_NOT_FOUND {
                        return Err(format!("Credential Manager refused the delete (error {err})"));
                    }
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_roundtrip() {
        let s = MemoryStore::default();
        assert_eq!(s.get(API_KEY), None);
        s.set(API_KEY, "abc").unwrap();
        assert_eq!(s.get(API_KEY).as_deref(), Some("abc"));
        s.delete(API_KEY).unwrap();
        assert_eq!(s.get(API_KEY), None);
    }

    /// Writes, reads and deletes a throwaway entry in the real Credential
    /// Manager (`AnimationSpooferTest-<random>:probe`). It never touches the
    /// app's own entries.
    #[cfg(windows)]
    #[test]
    fn credential_manager_roundtrip() {
        let mut r = [0u8; 4];
        getrandom::getrandom(&mut r).unwrap();
        let store = CredentialManager::new(&format!("AnimationSpooferTest-{:08x}", u32::from_le_bytes(r)));
        store.set("probe", "secret-value").unwrap();
        assert_eq!(store.get("probe").as_deref(), Some("secret-value"));
        store.delete("probe").unwrap();
        assert_eq!(store.get("probe"), None);
        store.delete("probe").unwrap();
    }
}
