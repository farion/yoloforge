use std::{collections::BTreeSet, env, fs, path::PathBuf};

fn main() {
    let path=PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../shared/intent-states.tsv");
    println!("cargo:rerun-if-changed={}",path.display());
    let contract=fs::read_to_string(path).unwrap();
    let setting=|key:&str|contract.lines().find_map(|line|
        line.strip_prefix(&format!("# {key}="))).expect("Missing intent state setting");
    let rows=contract.lines().filter(|l|!l.is_empty() && !l.starts_with('#'))
        .map(|line|line.split('\t').collect::<Vec<_>>()).collect::<Vec<_>>();
    let mut codes=BTreeSet::new();
    let mut variants=BTreeSet::new();
    for row in &rows {
        assert_eq!(row.len(),7,"Invalid intent state contract row: {row:?}");
        assert!(codes.insert(row[0]) && variants.insert(row[1]),"Duplicate intent state");
    }
    for row in &rows {
        let parent=rows.iter().find(|candidate|candidate[1]==row[2]).expect("Invalid lifecycle");
        assert_eq!(parent[1],parent[2],"Lifecycle must be a terminal classification, not a second state chain");
        let mut actions=BTreeSet::new();
        for action in row[6].split(',') {
            assert!(matches!(action,"edit"|"cancel"|"prompt"|"retry"|"validate"|"reopen"|"enqueue"
                |"answer"|"implement"|"close"|"reconcile"|"handoff"|"approve"|"manual"),"Unknown action");
            assert!(actions.insert(action),"Duplicate state action");
        }
    }
    let mut code=String::from(
        "#[derive(Clone,Copy,Debug,Eq,PartialEq,serde::Serialize,serde::Deserialize)]\n\
         pub enum TicketState {\n");
    let aliases=setting("aliases").split(',').map(|alias|
        alias.split_once(':').expect("Invalid legacy state alias")).collect::<Vec<_>>();
    for (old,variant) in &aliases {
        assert!(!codes.contains(old) && variants.contains(variant),"Invalid legacy state alias");
    }
    for row in &rows {
        for (old,variant) in &aliases {
            if *variant==row[1] {code.push_str(&format!("#[serde(alias={old:?})]\n"));}
        }
        code.push_str(&format!("#[serde(rename={:?})] {},\n",row[0],row[1]));
    }
    code.push_str("}\nimpl TicketState {\npub const ALL:&'static [Self]=&[");
    for row in &rows {code.push_str(&format!("Self::{},",row[1]));}
    code.push_str("];\n");
    for (name,ty,index) in [("code","&'static str",0),("label_de","&'static str",4),
        ("label_en","&'static str",5),("actions","&'static str",6)] {
        code.push_str(&format!("pub const fn {name}(self)->{ty} {{match self {{"));
        for row in &rows {code.push_str(&format!("Self::{}=>{:?},",row[1],row[index]));}
        code.push_str("}}\n");
    }
    code.push_str("pub const fn lifecycle(self)->Self {match self {");
    for row in &rows {code.push_str(&format!("Self::{}=>Self::{},",row[1],row[2]));}
    code.push_str("}}\npub const fn overview(self)->IntentOverviewColumn {match self {");
    for row in &rows {code.push_str(&format!("Self::{}=>IntentOverviewColumn::{},",row[1],row[3]));}
    code.push_str("}}\npub const fn requires_attention(self)->bool {match self {");
    for row in &rows {
        let attention=setting("attention_lifecycles").split(',').any(|v|v==row[2])
            || setting("attention_states").split(',').any(|v|v==row[1])
            || row[6].split(',').any(|action|setting("attention_actions").split(',').any(|v|v==action));
        code.push_str(&format!("Self::{}=>{attention},",row[1]));
    }
    code.push_str("}}\npub const fn tone(self)->&'static str {match self {");
    for row in &rows {
        let tones=["neutral","warning","error"].into_iter().filter(|tone|
            setting(&format!("tone_{tone}")).split(',').any(|v|v==row[1])).collect::<Vec<_>>();
        assert!(tones.len()<=1,"Conflicting intent presentation tone");
        code.push_str(&format!("Self::{}=>{:?},",row[1],tones.first().copied().unwrap_or("info")));
    }
    code.push_str("}}\npub fn parse(raw:&str)->Option<Self> {match raw {");
    for row in &rows {code.push_str(&format!("{:?}=>Some(Self::{}),",row[0],row[1]));}
    for (old,variant) in &aliases {code.push_str(&format!("{old:?}=>Some(Self::{variant}),"));}
    code.push_str("_=>None}}\n}\n");
    code.push_str(&format!("pub const INTENT_STATE_CAPABILITY:&str={:?};\n",
        setting("capability")));
    let visible:u64=setting("completion_visible_ms").parse().unwrap();
    assert_eq!(visible,120_000,"The user requires two minutes");
    code.push_str(&format!("pub const INTENT_COMPLETION_VISIBLE_MS:u64={visible};\n"));
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("intent_states.rs"),code).unwrap();
}
