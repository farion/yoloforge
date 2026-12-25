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
