//! API keys in the OS credential store: macOS Keychain, Windows Credential Manager,
//! Secret Service on Linux. Keys are read once and cached, so the store is not hit on
//! every translation. The cache is shared: features that use the same credential
//! (see [`super::llm`]) read the same entry.

use std::collections::HashMap;
use std::sync::Mutex;

/// The bundle identifier (`identifier` in tauri.conf.json).
const SERVICE: &str = "io.github.phuongbv00.langsweet";

#[derive(Default)]
pub struct Secrets(Mutex<HashMap<String, String>>);

impl Secrets {
    /// The stored value, or "" when there is none (or the store is unavailable).
    pub fn get(&self, account: &str) -> String {
        if let Some(value) = self.0.lock().unwrap().get(account) {
            return value.clone();
        }
        let value = match keyring::Entry::new(SERVICE, account).and_then(|e| e.get_password()) {
            Ok(value) => value,
            Err(keyring::Error::NoEntry) => String::new(),
            Err(error) => {
                log::warn!("could not read {account} from the credential store: {error}");
                String::new()
            }
        };
        self.0.lock().unwrap().insert(account.to_string(), value.clone());
        value
    }

    /// Like [`Self::set`], but without a working store the value still lasts until the app quits.
    pub fn remember(&self, account: &str, value: &str) {
        if let Err(error) = self.set(account, value) {
            log::warn!("{account}: {error}");
            self.0.lock().unwrap().insert(account.to_string(), value.to_string());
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
        self.0.lock().unwrap().insert(account.to_string(), value.to_string());
        Ok(())
    }
}
