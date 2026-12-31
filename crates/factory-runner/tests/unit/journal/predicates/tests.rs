use super::*;
#[test]
fn indexed_policy_is_exact_and_query_does_not_read_full_text() {
    let db = Connection::open_in_memory().unwrap();
    register(&db).unwrap();
    db.execute_batch(
        "CREATE TABLE evidence(id INTEGER PRIMARY KEY,summary TEXT NOT NULL);
        CREATE INDEX evidence_blocked ON evidence(runner_publication_blocked(summary),id);",
    )
    .unwrap();
    for (i,text) in [
        "[yoloforge:publication-blocked] x",
        "x\nErgebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert: x",
        "[yoloforge:publication-conflict] x",
        "prefix [yoloforge:publication-blocked]",
        "x\0\nErgebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert: retained",
        "λ",
    ].iter().enumerate() {
        db.execute("INSERT INTO evidence VALUES(?1,?2)",rusqlite::params![i as i64,text]).unwrap();
        let actual:bool=db.query_row("SELECT runner_publication_blocked(summary) FROM evidence WHERE id=?1",[i as i64],|r|r.get(0)).unwrap();
        assert_eq!(actual,publication_was_blocked(text));
    }
    let detail:String=db.query_row("EXPLAIN QUERY PLAN SELECT id FROM evidence WHERE runner_publication_blocked(summary)=1 AND id>0 ORDER BY id LIMIT 1",[],|r|r.get(3)).unwrap();
    assert!(
        detail.contains("USING COVERING INDEX evidence_blocked")
            || detail.contains("USING INDEX evidence_blocked"),
        "{detail}"
    );
}
