//! API keys in the OS credential store: macOS Keychain, Windows Credential Manager,
//! Secret Service on Linux. Keys are read once and cached, so the store is not hit on
//! every translation. The cache is shared: features that use the same credential
//! (see [`super::llm`]) read the same entry.
//!
//! macOS may ask the user before it hands out a key (it does for a new build of the app), and
//! the read then waits for the answer. So never call [`Secrets::get`] on the main thread, read
//! a key only when it is about to be used, and use [`Secrets::has`] to know if there is one.

use std::collections::HashMap;
use std::sync::Mutex;

/// The bundle identifier (`identifier` in tauri.conf.json).
const SERVICE: &str = "io.github.phuongbv00.langsweet";

#[derive(Default)]
pub struct Secrets {
    cache: Mutex<HashMap<String, String>>,
    /// Held during a read: whoever needs the same key meanwhile waits for it instead of
    /// making the store ask twice.
    reading: Mutex<()>,
}

impl Secrets {
    fn cached(&self, account: &str) -> Option<String> {
        self.cache.lock().unwrap().get(account).cloned()
    }

    /// Whether there is a value, without reading it: never asks the user.
    pub fn has(&self, account: &str) -> bool {
        self.cached(account).is_some_and(|value| !value.is_empty()) || self.stored(account)
    }

    #[cfg(target_os = "macos")]
    fn stored(&self, account: &str) -> bool {
        use security_framework::item::{ItemClass, ItemSearchOptions};
        ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(SERVICE)
            .account(account)
            .load_attributes(true)
            .search()
            .is_ok_and(|found| !found.is_empty())
    }

    #[cfg(not(target_os = "macos"))]
    fn stored(&self, account: &str) -> bool {
        !self.get(account).is_empty()
    }

    /// The stored value, or "" when there is none (or the store is unavailable). May wait for
    /// the user.
    pub fn get(&self, account: &str) -> String {
        if let Some(value) = self.cached(account) {
            return value;
        }
        let _reading = self.reading.lock().unwrap();
        if let Some(value) = self.cached(account) {
            return value;
        }
        let value = match keyring::Entry::new(SERVICE, account).and_then(|e| e.get_password()) {
            Ok(value) => value,
            Err(keyring::Error::NoEntry) => String::new(),
            Err(error) => {
                log::warn!("could not read {account} from the credential store: {error}");
                String::new()
            }
        };
        self.cache.lock().unwrap().insert(account.to_string(), value.clone());
        value
    }

    /// Like [`Self::set`], but without a working store the value still lasts until the app quits.
    pub fn remember(&self, account: &str, value: &str) {
        if let Err(error) = self.set(account, value) {
            log::warn!("{account}: {error}");
            self.cache.lock().unwrap().insert(account.to_string(), value.to_string());
        }
    }

    /// Stores `value`; an empty value deletes the entry.
    pub fn set(&self, account: &str, value: &str) -> Result<(), String> {
        let value = value.trim();
        let entry = keyring::Entry::new(SERVICE, account).map_err(|e| e.to_string())?;
        let result = if value.is_empty() {
            match entry.delete_credential() {
                Err(keyring::Error::NoEntry) => Ok(()),
                other => other,
            }
        } else {
            entry.set_password(value)
        };
        result.map_err(|e| format!("Could not save the API key: {e}"))?;
        self.cache.lock().unwrap().insert(account.to_string(), value.to_string());
        Ok(())
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::process::Command;

    /// Puts a temporary item in the login keychain. Another program made it, as an older build
    /// of the app would have: reading it asks the user, `has` must not.
    #[test]
    #[ignore = "uses the login keychain"]
    fn has_does_not_ask() {
        let account = format!("test-{}", std::process::id());
        let security = |args: &[&str]| Command::new("security").args(args).output().unwrap().status.success();
        let secrets = Secrets::default();
        assert!(!secrets.has(&account));
        assert!(security(&["add-generic-password", "-s", SERVICE, "-a", &account, "-w", "x"]));
        let started = std::time::Instant::now();
        let found = secrets.has(&account);
        let elapsed = started.elapsed();
        assert!(security(&["delete-generic-password", "-s", SERVICE, "-a", &account]));
        assert!(found);
        assert!(elapsed.as_secs() < 2, "{elapsed:?}");
        assert!(!secrets.has(&account));
    }
}
