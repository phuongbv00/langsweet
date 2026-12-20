//! Translations already received, keyed by target and source text. Screenshots of the same
//! app repeat most of their labels, which then cost nothing.

use std::collections::{HashMap, VecDeque};

pub struct TranslationCache {
    capacity: usize,
    entries: HashMap<(String, String), String>,
    order: VecDeque<(String, String)>,
}

impl TranslationCache {
    pub fn new(capacity: usize) -> Self {
        Self { capacity, entries: HashMap::new(), order: VecDeque::new() }
    }

    pub fn get(&self, target: &str, text: &str) -> Option<&String> {
        self.entries.get(&(target.to_string(), text.to_string()))
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    pub fn insert(&mut self, target: &str, text: &str, translation: &str) {
        let key = (target.to_string(), text.to_string());
        if self.entries.insert(key.clone(), translation.to_string()).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
    }
}

impl Default for TranslationCache {
    fn default() -> Self {
        Self::new(2_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_and_evicts_oldest() {
        let mut cache = TranslationCache::new(2);
        cache.insert("vi", "Open", "Mở");
        cache.insert("vi", "Close", "Đóng");
        cache.insert("vi", "Open", "Mở ra"); // update, no new slot
        assert_eq!(cache.get("vi", "Open").unwrap(), "Mở ra");
        assert_eq!(cache.get("en", "Open"), None);
        cache.insert("vi", "Save", "Lưu");
        assert_eq!(cache.get("vi", "Open"), None);
        assert_eq!(cache.get("vi", "Save").unwrap(), "Lưu");
    }
}
