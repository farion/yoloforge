#[cfg(test)]
pub fn question_summary(q: &Question) -> String {
    if let Some(title) = q.external.payload["title"]
        .as_str()
        .map(str::trim)
        .filter(|title| !title.is_empty() && !generic_question_title(title))
    {
        return title.to_string();
    }
    let titles: Vec<_> = q.external.payload["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|field| field["hidden"] != true)
        .filter_map(|field| field["title"].as_str().or(field["description"].as_str()))
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .collect();
    if !titles.is_empty() {
        return titles.join(" · ");
    }
    q.external.payload["description"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(if q.external.kind == QuestionKind::Permission {
            crate::tr!("Berechtigung")
        } else {
            crate::tr!("Rückfrage")
        })
        .to_string()
}
