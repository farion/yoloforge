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
mod tests {
    use super::*;

    #[test]
    fn stateless_statement_cache_reuses_handles_and_isolates_connections() {
        let mut first = StatementCache::default();
        let mut second = StatementCache::default();
        let mut preparations = 0;
        for _ in 0..20 {
            let handle = first.get("SELECT $1").unwrap_or_else(|| {
                preparations += 1;
                first.insert("SELECT $1", 42);
                42
            });
            assert_eq!(handle, 42);
        }
        assert_eq!(preparations, 1);
        assert_eq!(second.get("SELECT $1"), None::<i32>);
        first.clear();
        assert_eq!(first.get("SELECT $1"), None);
        assert_eq!(first.bytes, 0);
    }

    #[test]
    fn stateless_statement_cache_bounds_sql_memory_and_evicts_least_recently_used() {
        let mut cache = StatementCache::default();
        for i in 0..128 { cache.insert(&format!("SELECT {i}"), i); }
        assert_eq!(cache.get("SELECT 0"), Some(0));
        cache.insert("SELECT 128", 128);
        assert_eq!(cache.get("SELECT 1"), None);
        assert_eq!(cache.get("SELECT 0"), Some(0));
        let large = " ".repeat(StatementCache::<i32>::MAX_SQL_BYTES);
        cache.insert(&large, 1000);
        assert_eq!(cache.entries.len(), 1);
        cache.insert(&(large.clone() + " "), 2000);
        assert_eq!(cache.entries.len(), 1);
        cache.insert(&large, 3000);
        assert_eq!(cache.get(&large), Some(3000));
        assert_eq!(cache.bytes, large.len());
        cache.insert("SELECT 2", 2);
        assert_eq!(cache.get(&large), None);
        assert_eq!(cache.bytes, 8);
    }
}
