#[cfg(test)]
pub fn question_field_count(q: &Question) -> usize {
    q.external.payload["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|field| field["hidden"] != true)
        .count()
}
