//! Header SELECTs over the original native attributes. No cached projection,
//! auxiliary read table, view, trigger, or JSON reconstruction is involved.
use factory_core::native_archive::{ArchiveKind as K,TABLES};

fn integer(name:&str)->String {
    // Native JSON numbers can be stored in any numeric slot (e.g. 42.0).
    // Do not discard integral real values or round fractional counters.
    format!("COALESCE(n.{name}_signed::numeric,n.{name}_unsigned,
        CASE WHEN n.{name}_real=trunc(n.{name}_real)
        THEN trunc(n.{name}_real::numeric,0) END)")
}
fn attachment_predicate()->String {
    let mut relations=vec![];
    for table in TABLES {
        let mut terms=vec![];
        for column in table.columns {
            if matches!(column.kind,K::Text|K::ObjectText) {
                let c=format!("f.{}_utf8",column.name);
                terms.push(format!("(substring({c} from 1 for 5)=convert_to('data:','UTF8') AND position(convert_to(';base64,','UTF8') in {c})>0)"));
            }
        }
        for data in table.columns.iter().filter(|c|c.path.last()==Some(&"data")) {
            let prefix=&data.path[..data.path.len()-1];
            let mimes=["mime","mimeType","mediaType"].into_iter().filter_map(|key|
                table.columns.iter().find(|c|c.path.last()==Some(&key) && c.path[..c.path.len()-1]==*prefix))
                .map(|c|format!("WHEN f.{}_state<>0 THEN f.{}_utf8",c.name,c.name)).collect::<Vec<_>>();
            if !mimes.is_empty() {
                terms.push(format!("((CASE {} ELSE NULL END) IS NOT NULL AND octet_length(f.{}_utf8)>0)",
                    mimes.join(" "),data.name));
            }
        }
        if table.name.ends_with("_tool_payload") {
            terms.push(format!("(f.key_utf8=convert_to('data','UTF8') AND octet_length(f.text_utf8)>0
                AND EXISTS(SELECT 1 FROM {} mime WHERE mime.sequence=f.sequence
                    AND mime.position_0=f.position_0
                    AND mime.parent_signed IS NOT DISTINCT FROM f.parent_signed
                    AND mime.key_utf8 IN (convert_to('mime','UTF8'),convert_to('mimeType','UTF8'),convert_to('mediaType','UTF8'))
                    AND mime.text_utf8 IS NOT NULL))",table.name));
        }
        if !terms.is_empty() {
            relations.push(format!("EXISTS(SELECT 1 FROM {} f WHERE f.sequence=h.sequence AND ({}))",table.name,terms.join(" OR ")));
        }
    }
    relations.join(" OR ")
}

/// Expand only SELECT callers which actually need native headers. PostgreSQL
/// prunes unused scalar columns; attachment scans appear only in purge queries.
pub(super) fn query(sql:&str)->String {
    query_relation(sql, "archive_messages")
}

/// Pick the indexed cursor page BEFORE inspecting native attachment fields.
/// A LIMIT after an attachment predicate can otherwise scan the entire tail of
/// a text-only conversation in search of a match which does not exist.
pub(super) fn purge_page_query() -> String {
    let projected=query_relation(
        "SELECT sequence,estimated_bytes,has_inline_attachment FROM purge_page", "purge_page");
    format!("WITH purge_page AS MATERIALIZED (
        SELECT sequence,command_id,message_id,fingerprint,sample_revision,captured_unix_ms,estimated_bytes
        FROM archive_messages WHERE command_id=$1 AND sequence>$2 ORDER BY sequence LIMIT 1)
        {projected}")
}

fn query_relation(sql: &str, relation: &str) -> String {
    let token_names=["tokens_input","tokens_output","tokens_reasoning","tokens_cache_read","tokens_cache_write"];
    let valid=token_names.iter().map(|n|format!("{} BETWEEN 0 AND 18446744073709551615",integer(n))).collect::<Vec<_>>().join(" AND ");
    let tokens=token_names.iter().map(|n|format!("{} AS {n}",integer(n))).collect::<Vec<_>>().join(",");
    let created=integer("time_created");
    let attachments=if sql.contains("has_inline_attachment") {attachment_predicate()} else {"false".into()};
    let source=format!("(SELECT h.sequence,h.command_id,h.message_id,h.fingerprint,h.sample_revision,
        h.captured_unix_ms,h.estimated_bytes,
        convert_from(n.type_utf8,'UTF8') AS message_type,
        n.session_id_utf8 AS native_session,
        CASE WHEN {created} BETWEEN -9223372036854775808 AND 9223372036854775807 THEN {created}::bigint END AS created_ms,
        (n.time_completed_signed IS NOT NULL OR n.time_completed_unsigned IS NOT NULL) AS completed,
        n.model_provider_id_utf8 AS provider_id,n.model_id_utf8 AS model_id,
        COALESCE(n.cost_signed::double precision,n.cost_unsigned::double precision,n.cost_real) AS cost_usd,
        COALESCE(({valid}),false) AS tokens_present,{tokens},
        (n.type_utf8=convert_to('location-switched','UTF8') AND n.previous_location_directory_utf8 IS NOT NULL
          AND n.location_directory_utf8 IS DISTINCT FROM n.previous_location_directory_utf8) AS location_switched,
        ({attachments}) AS has_inline_attachment
        FROM {relation} h JOIN archive_native n ON n.sequence=h.sequence)");
    sql.replace(relation,&source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_purge_bounds_the_native_page_before_attachment_inspection() {
        let sql=purge_page_query();
        let (page,projection)=sql.split_once("LIMIT 1)").unwrap();
        assert!(page.contains("purge_page AS MATERIALIZED"));
        assert!(page.contains("command_id=$1 AND sequence>$2 ORDER BY sequence"));
        assert!(!page.contains("has_inline_attachment"));
        assert!(!page.contains("base64"));
        assert!(projection.contains("FROM purge_page h JOIN archive_native"));
        assert!(projection.contains("AS has_inline_attachment"));
    }

    #[test]
    fn stateless_usage_headers_read_all_native_number_slots_without_rounding() {
        let sql=query("SELECT tokens_input,created_ms FROM archive_messages a");
        for name in ["tokens_input","tokens_output","tokens_reasoning","tokens_cache_read",
            "tokens_cache_write","time_created"] {
            let expression=integer(name);
            assert!(sql.contains(&expression));
            assert!(expression.contains(&format!("n.{name}_real=trunc(n.{name}_real)")));
            assert!(expression.contains(&format!("trunc(n.{name}_real::numeric,0)")));
        }
        assert!(sql.contains("BETWEEN 0 AND 18446744073709551615"));
        assert!(sql.contains("JOIN archive_native n ON n.sequence=h.sequence"));
    }

}

pub(super) fn file_reference_sql()->String {
    let mut selects=TABLES.iter().filter(|t|!t.path.contains(&"__yoloforge_files_v1") && t.columns.iter().any(|c|c.path==["uri"])
        && t.columns.iter().any(|c|c.path==["mime"]))
        .map(|t| {
            let mut root=t;
            while let Some(parent)=root.parent {
                if TABLES[parent].parent.is_none() {break;}
                root=&TABLES[parent];
            }
            let rank=match root.path.first().copied() {
                Some("content")=>0,Some("files")=>1,Some("images")=>2,Some("parts")=>3,_=>4,
            };
            let inner=if t.positions.len()>1 {"position_1"} else {"-1::bigint"};
            format!("SELECT uri_utf8,{rank} AS source_order,position_0 AS outer_position,{inner} AS inner_position
            FROM {} WHERE sequence=$1 AND mime_utf8 IS NOT NULL
            AND octet_length(uri_utf8)<=8192 AND octet_length(mime_utf8)<=200
            AND substring(uri_utf8 from 1 for 5)<>convert_to('data:','UTF8')",t.name)
        })
        .collect::<Vec<_>>();
    let tool_sources=TABLES.iter().filter(|t|t.name.ends_with("_tool_payload")).map(|table| {
        let rank=if table.path==["tool_payload"] && table.name.contains("_content_") {0} else {3};
        format!("SELECT {rank} AS source_order,position_0 AS outer_position,position_1 AS node_position,
            parent_signed,key_utf8,text_utf8 FROM {} WHERE sequence=$1",table.name)
    }).collect::<Vec<_>>().join(" UNION ALL ");
    selects.push("SELECT uri.text_utf8 AS uri_utf8,uri.source_order,uri.outer_position,
        uri.node_position AS inner_position FROM tool_values uri
        JOIN tool_values mime ON mime.source_order=uri.source_order AND mime.outer_position=uri.outer_position
            AND mime.parent_signed IS NOT DISTINCT FROM uri.parent_signed
        WHERE uri.key_utf8=convert_to('uri','UTF8') AND mime.key_utf8=convert_to('mime','UTF8')
            AND mime.text_utf8 IS NOT NULL AND uri.text_utf8 IS NOT NULL
            AND octet_length(uri.text_utf8)<=8192 AND octet_length(mime.text_utf8)<=200
            AND substring(uri.text_utf8 from 1 for 5)<>convert_to('data:','UTF8')".into());
    format!("WITH RECURSIVE raw_tool_values AS ({tool_sources}), tool_values AS (
        SELECT v.*,3 AS depth FROM raw_tool_values v WHERE parent_signed IS NULL
            AND key_utf8 IS DISTINCT FROM convert_to('__yoloforge_files_v1','UTF8')
        UNION ALL SELECT child.*,parent.depth+1 FROM raw_tool_values child
            JOIN tool_values parent ON parent.source_order=child.source_order
                AND parent.outer_position=child.outer_position AND child.parent_signed=parent.node_position
            WHERE parent.depth<33 AND child.key_utf8 IS DISTINCT FROM convert_to('__yoloforge_files_v1','UTF8')
        ), candidates AS ({}), first_occurrences AS (
        SELECT uri_utf8,source_order,outer_position,inner_position,
          ROW_NUMBER() OVER(PARTITION BY uri_utf8 ORDER BY source_order,outer_position,inner_position) AS occurrence
        FROM candidates), retained_refs AS (
          SELECT uri_utf8 FROM first_occurrences WHERE occurrence=1
          ORDER BY source_order,outer_position,inner_position LIMIT 16)
        SELECT EXISTS(SELECT 1 FROM retained_refs WHERE uri_utf8=$2)",selects.join(" UNION ALL "))
}
