//! Connection-local LRU of driver handles, never rows, parameters or business state.
use std::collections::VecDeque;

pub(super) struct StatementCache<T> {
    entries: VecDeque<(String, T)>,
    bytes: usize,
}

impl<T: Clone> Default for StatementCache<T> {
    fn default() -> Self {
        Self { entries: VecDeque::new(), bytes: 0 }
    }
}

impl<T: Clone> StatementCache<T> {
    const CAPACITY: usize = 128;
    const MAX_SQL_BYTES: usize = 2 * 1024 * 1024;

    pub fn get(&mut self, sql: &str) -> Option<T> {
        let index = self.entries.iter().position(|(key, _)| key == sql)?;
        let entry = self.entries.remove(index)?;
        let handle = entry.1.clone();
        self.entries.push_back(entry);
        Some(handle)
    }

    pub fn insert(&mut self, sql: &str, handle: T) {
        if sql.len() > Self::MAX_SQL_BYTES { return; }
        if let Some(index) = self.entries.iter().position(|(key, _)| key == sql) {
            self.bytes -= self.entries.remove(index).unwrap().0.len();
        }
        while self.entries.len() >= Self::CAPACITY || self.bytes + sql.len() > Self::MAX_SQL_BYTES {
            self.bytes -= self.entries.pop_front().unwrap().0.len();
        }
        self.bytes += sql.len();
        self.entries.push_back((sql.to_owned(), handle));
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/database/statement_cache/tests.rs"]
mod tests;
