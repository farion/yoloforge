//! Defer attachment bytes before they cross the DB connection, not after
//! allocating and deserializing every historical input in the HTTP worker.
//! Keep array order, metadata and all other record fields unchanged.
pub(super) const TICKETS: &str = "
    SELECT jsonb_set(jsonb_set(j.value, '{images}',
        COALESCE((SELECT jsonb_agg(item || '{\"data\":\"\"}'::jsonb ORDER BY pos)
            FROM jsonb_array_elements(j.value->'images') WITH ORDINALITY a(item,pos)), '[]'::jsonb)),
        '{files}', COALESCE((SELECT jsonb_agg(item || '{\"data\":\"\"}'::jsonb ORDER BY pos)
            FROM jsonb_array_elements(j.value->'files') WITH ORDINALITY a(item,pos)), '[]'::jsonb))::text
    FROM tickets t CROSS JOIN LATERAL (SELECT t.data::jsonb AS value OFFSET 0) j
    WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
    ORDER BY t.rowid NULLS FIRST";

pub(super) const COMMANDS: &str = "
    SELECT (CASE WHEN jsonb_typeof(j.value->'agent_spec')='object' THEN
        jsonb_set(j.value, '{agent_spec}', jsonb_set(jsonb_set(j.value->'agent_spec', '{images}',
            COALESCE((SELECT jsonb_agg(item || '{\"data\":\"\"}'::jsonb ORDER BY pos)
                FROM jsonb_array_elements(j.value->'agent_spec'->'images') WITH ORDINALITY a(item,pos)), '[]'::jsonb)),
            '{files}', COALESCE((SELECT jsonb_agg(item || '{\"data\":\"\"}'::jsonb ORDER BY pos)
                FROM jsonb_array_elements(j.value->'agent_spec'->'files') WITH ORDINALITY a(item,pos)), '[]'::jsonb)))
        ELSE j.value END)::text
    FROM commands c CROSS JOIN LATERAL (SELECT c.data::jsonb AS value OFFSET 0) j
    ORDER BY c.rowid NULLS FIRST";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{database::Connection, store::records};
    use serde_json::{json, Value};

    #[test]
    fn database_projection_defers_only_bytes_preserving_order_metadata_and_full_records() {
        let mut db = Connection::open_test(":memory:").unwrap();
        db.execute_batch("CREATE TABLE tickets(id TEXT,data TEXT,rowid BIGINT);
            CREATE TABLE deleted_intents(ticket_id TEXT);
            CREATE TABLE commands(data TEXT,rowid BIGINT);").unwrap();
        let inputs = json!({
            "images":[{"name":"second","data":"x".repeat(1_000_000),"hash":"two"},
                {"name":"first","data":"y".repeat(1_000_000),"hash":"one"}],
            "files":[{"name":"notes","data":"z".repeat(1_000_000),"mime":"text/plain"}]
        });
        let ticket = json!({"title":"kept","images":inputs["images"],"files":inputs["files"]});
        let command = json!({"id":"agent","agent_spec":{
            "prompt":"unchanged","images":inputs["images"],"files":inputs["files"]},
            "result":{"summary":"kept"}});
        db.execute("INSERT INTO tickets VALUES($1,$2,1)", crate::pg_params!["visible", ticket.to_string()]).unwrap();
        db.execute("INSERT INTO tickets VALUES($1,$2,2)", crate::pg_params!["deleted", ticket.to_string()]).unwrap();
        db.execute("INSERT INTO deleted_intents VALUES($1)", ["deleted"]).unwrap();
        for (i, value) in [json!({"id":"missing-spec"}), json!({"id":"null-spec","agent_spec":null}), command.clone()].iter().enumerate() {
            db.execute("INSERT INTO commands VALUES($1,$2)", crate::pg_params![value.to_string(), i]).unwrap();
        }
        let tx = db.read_transaction().unwrap();
        let projected: Vec<Value> = records(&tx, TICKETS).unwrap();
        let commands: Vec<Value> = records(&tx, COMMANDS).unwrap();
        let mut expected = ticket.clone();
        for key in ["images","files"] {
            for item in expected[key].as_array_mut().unwrap() { item["data"] = json!(""); }
        }
        assert_eq!(projected, vec![expected]);
        assert_eq!(commands[0], json!({"id":"missing-spec"}));
        assert_eq!(commands[1], json!({"id":"null-spec","agent_spec":null}));
        let mut expected = command.clone();
        for key in ["images","files"] {
            for item in expected["agent_spec"][key].as_array_mut().unwrap() { item["data"] = json!(""); }
        }
        assert_eq!(commands[2], expected);
        assert!(serde_json::to_string(&commands).unwrap().len() < 500);
        let originals: Vec<Value> = records(&tx, "SELECT data FROM commands ORDER BY rowid").unwrap();
        assert_eq!(originals[2], command, "Lazy input loading must still receive the original bytes");
        let originals: Vec<Value> = records(&tx, "SELECT data FROM tickets ORDER BY rowid").unwrap();
        assert_eq!(originals, vec![ticket.clone(), ticket]);
    }
}
