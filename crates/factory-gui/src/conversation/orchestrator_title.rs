use super::*;

/// Only project the exact title/MCP response. Unknown fields or other JSON
/// remain literal so presentation never drops native response data.
fn parse(text:&str)->Option<(String,Vec<String>)> {
    let value:Value=serde_json::from_str(text).ok()?;
    let object=value.as_object()?;
    if object.len()!=2 {return None;}
    let title=object.get("intent_title")?.as_str()?.to_owned();
    let mcps=object.get("required_mcps")?.as_array()?.iter()
        .map(|value|value.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()?;
    Some((title,mcps))
}

pub(super) fn render(ui:&mut egui::Ui,text:&str)->bool {
    let Some((title,mcps))=parse(text) else{return false;};
    let response=ui.scope(|ui|{
        read_text(ui,&format!("{}: {title}",crate::tr!("Titel")),true);
        let value=if mcps.is_empty(){crate::tr!("Keine").to_owned()}else{mcps.join(", ")};
        read_text(ui,&format!("{}: {value}",crate::tr!("Benötigte MCPs")),true);
    }).response;
    copy_block(ui,&response,||text.to_owned());
    true
}

#[cfg(test)]
#[path = "../../tests/unit/conversation/orchestrator_title.rs"]
mod tests;
