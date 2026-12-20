//! Background tasks keyed by feature ("selection", later "live"): starting a job cancels
//! the previous one with the same key.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;

use tauri::async_runtime::{self, JoinHandle};

#[derive(Default)]
pub struct Jobs(Mutex<HashMap<&'static str, JoinHandle<()>>>);

impl Jobs {
    pub fn spawn<F>(&self, key: &'static str, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let handle = async_runtime::spawn(future);
        if let Some(previous) = self.0.lock().unwrap().insert(key, handle) {
            previous.abort();
        }
    }

    pub fn cancel(&self, key: &str) {
        if let Some(handle) = self.0.lock().unwrap().remove(key) {
            handle.abort();
        }
    }
}
