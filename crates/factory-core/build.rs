use std::{collections::BTreeSet, env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=YOLOFORGE_BUILD_SOURCE");
    println!("cargo:rerun-if-changed=build.rs");
    let path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../shared/intent-states.tsv");
    println!("cargo:rerun-if-changed={}", path.display());
    let contract = fs::read_to_string(path).unwrap();
    let details_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../shared/intent-state-details.tsv");
    println!("cargo:rerun-if-changed={}", details_path.display());
    let details_text = fs::read_to_string(details_path).unwrap();
    let mut details = std::collections::BTreeMap::new();
    for line in details_text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let fields = line.split('\t').collect::<Vec<_>>();
        assert_eq!(fields.len(), 3, "Invalid Intent explanation");
        for variant in fields[0].split(',') {
            assert!(
                details.insert(variant, (fields[1], fields[2])).is_none(),
                "Duplicate Intent explanation"
            );
        }
    }
    let setting = |key: &str| {
        contract
            .lines()
            .find_map(|line| line.strip_prefix(&format!("# {key}=")))
            .expect("Missing intent state setting")
    };
    let rows = contract
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let mut codes = BTreeSet::new();
    let mut variants = BTreeSet::new();
    for row in &rows {
        assert_eq!(row.len(), 7, "Invalid intent state contract row: {row:?}");
        assert!(
            codes.insert(row[0]) && variants.insert(row[1]),
            "Duplicate intent state"
        );
    }
    for row in &rows {
        let parent = rows
            .iter()
            .find(|candidate| candidate[1] == row[2])
            .expect("Invalid lifecycle");
        assert_eq!(
            parent[1], parent[2],
            "Lifecycle must be a terminal classification, not a second state chain"
        );
        let mut actions = BTreeSet::new();
        for action in row[6].split(',') {
            assert!(
                matches!(
                    action,
                    "edit"
                        | "cancel"
                        | "prompt"
                        | "retry"
                        | "validate"
                        | "reopen"
                        | "enqueue"
                        | "answer"
                        | "implement"
                        | "close"
                        | "reconcile"
                        | "handoff"
                        | "approve"
                        | "accept"
                        | "manual"
                        | "implementation_prompt"
                ),
                "Unknown action {action:?} in intent state {:?}",
                row[0]
            );
            assert!(actions.insert(action), "Duplicate state action");
        }
    }
    let mut code = String::from(
        "#[derive(Clone,Copy,Debug,Eq,PartialEq,serde::Serialize,serde::Deserialize)]\n\
         pub enum TicketState {\n",
    );
    for row in &rows {
        code.push_str(&format!("#[serde(rename={:?})] {},\n", row[0], row[1]));
    }
    code.push_str("}\nimpl TicketState {\npub const ALL:&'static [Self]=&[");
    for row in &rows {
        code.push_str(&format!("Self::{},", row[1]));
    }
    code.push_str("];\n");
    code.push_str("pub const fn explanation(self,german:bool)->&'static str {match self {");
    for row in &rows {
        let (de, en) = details
            .get(row[1])
            .expect("Every Intent state needs an explanation");
        code.push_str(&format!(
            "Self::{}=>if german {{{de:?}}} else {{{en:?}}},",
            row[1]
        ));
    }
    code.push_str("}}\n");
    for (name, ty, index) in [
        ("code", "&'static str", 0),
        ("label_de", "&'static str", 4),
        ("label_en", "&'static str", 5),
        ("actions", "&'static str", 6),
    ] {
        code.push_str(&format!("pub const fn {name}(self)->{ty} {{match self {{"));
        for row in &rows {
            code.push_str(&format!("Self::{}=>{:?},", row[1], row[index]));
        }
        code.push_str("}}\n");
    }
    code.push_str("pub const fn lifecycle(self)->Self {match self {");
    for row in &rows {
        code.push_str(&format!("Self::{}=>Self::{},", row[1], row[2]));
    }
    code.push_str("}}\npub const fn overview(self)->IntentOverviewColumn {match self {");
    for row in &rows {
        code.push_str(&format!(
            "Self::{}=>IntentOverviewColumn::{},",
            row[1], row[3]
        ));
    }
    code.push_str("}}\npub const fn composer_mode(self) -> ComposerMode {match self {");
    let mut composer_states = BTreeSet::new();
    for mode in [
        "Supplement",
        "Discussion",
        "Interject",
        "Answer",
        "Locked",
        "Rework",
    ] {
        let key = format!("composer_{}", mode.to_ascii_lowercase());
        for variant in setting(&key).split(',') {
            assert!(
                variants.contains(variant) && composer_states.insert(variant),
                "Unknown or duplicate composer state: {variant}"
            );
            code.push_str(&format!("Self::{variant} => ComposerMode::{mode},"));
        }
    }
    assert_eq!(
        composer_states, variants,
        "Every Intent needs a composer mode"
    );
    code.push_str("}}\npub const fn requires_attention(self)->bool {match self {");
    for row in &rows {
        let attention = setting("attention_lifecycles")
            .split(',')
            .any(|v| v == row[2])
            || setting("attention_states").split(',').any(|v| v == row[1])
            || setting("pill_error").split(',').any(|v| v == row[1])
            || row[6]
                .split(',')
                .any(|action| setting("attention_actions").split(',').any(|v| v == action));
        code.push_str(&format!("Self::{}=>{attention},", row[1]));
    }
    code.push_str("}}\npub const fn tone(self)->&'static str {match self {");
    for row in &rows {
        let tones = ["neutral", "warning", "error"]
            .into_iter()
            .filter(|tone| {
                setting(&format!("tone_{tone}"))
                    .split(',')
                    .any(|v| v == row[1])
            })
            .collect::<Vec<_>>();
        assert!(tones.len() <= 1, "Conflicting intent presentation tone");
        let fallback = if setting("pill_error").split(',').any(|v| v == row[1]) {
            "error"
        } else if setting("pill_user").split(',').any(|v| v == row[1]) {
            "warning"
        } else {
            "info"
        };
        code.push_str(&format!(
            "Self::{}=>{:?},",
            row[1],
            tones.first().copied().unwrap_or(fallback)
        ));
    }
    code.push_str("}}\npub const fn pill_status(self)->&'static str {match self {");
    for row in &rows {
        let statuses = ["ready", "working", "technical", "user", "error", "inactive"]
            .into_iter()
            .filter(|status| {
                setting(&format!("pill_{status}"))
                    .split(',')
                    .any(|v| v == row[1])
            })
            .collect::<Vec<_>>();
        assert_eq!(
            statuses.len(),
            1,
            "Every Intent needs exactly one pill status: {}",
            row[0]
        );
        code.push_str(&format!("Self::{}=>{:?},", row[1], statuses[0]));
    }
    code.push_str("}}\npub const fn wait_yellow_after_ms(self)->Option<u64> {match self {");
    let mut waits = BTreeSet::new();
    for seconds in [60, 300, 900] {
        for variant in setting(&format!("wait_yellow_{seconds}")).split(',') {
            assert!(variants.contains(variant) && waits.insert(variant));
            code.push_str(&format!("Self::{variant}=>Some({}),", seconds * 1000));
        }
    }
    for variant in setting("wait_always_blue").split(',') {
        assert!(variants.contains(variant) && waits.insert(variant));
    }
    assert_eq!(waits, setting("pill_technical").split(',').collect());
    code.push_str("_=>None}}\n");
    code.push_str("pub fn presentation_status(self,since:u64,now:u64)->&'static str {
        if self.pill_status()!=\"technical\" {return self.pill_status();}
        if self.wait_yellow_after_ms().is_some_and(|limit|now.saturating_sub(since)>=limit) {
            \"technical\"
        } else {\"waiting\"}
    }\n/// Number of fulfilled Intent milestones, including skipped integration when no Git changes are needed.\n\
        pub const fn completed_milestones(self)->usize {match self {");
    for row in &rows {
        let progress = [0, 2, 3, 4, 5]
            .into_iter()
            .filter(|count| {
                setting(&format!("progress_{count}"))
                    .split(',')
                    .any(|v| v == row[1])
            })
            .collect::<Vec<_>>();
        assert!(
            progress.len() <= 1,
            "Conflicting Intent milestones for {}",
            row[0]
        );
        let fallback = if row[3] == "Validation" {
            if row[2] == "InProgress" {
                3
            } else {
                2
            }
        } else {
            1
        };
        code.push_str(&format!(
            "Self::{}=>{},",
            row[1],
            progress.first().copied().unwrap_or(fallback)
        ));
    }
    code.push_str("}}\npub const fn milestone_working(self)->bool {matches!(self,");
    let active = setting("progress_active")
        .split(',')
        .map(|variant| format!("Self::{variant}"))
        .collect::<Vec<_>>()
        .join("|");
    code.push_str(&active);
    code.push_str(
        ")}\n/// Index of the milestone that needs user action, if any.\n\
        pub const fn milestone_input(self)->Option<usize> {match self {",
    );
    let mut input_states = BTreeSet::new();
    for index in 0..5 {
        for variant in setting(&format!("progress_input_{index}")).split(',') {
            assert!(
                variants.contains(variant) && input_states.insert(variant),
                "Invalid or duplicate input milestone state: {variant}"
            );
            code.push_str(&format!("Self::{variant}=>Some({index}),"));
        }
    }
    code.push_str("_=>None}}\npub fn parse(raw:&str)->Option<Self> {match raw {");
    for row in &rows {
        code.push_str(&format!("{:?}=>Some(Self::{}),", row[0], row[1]));
    }
    code.push_str("_=>None}}\n}\n");
    code.push_str(&format!(
        "pub const INTENT_STATE_CAPABILITY:&str={:?};\n",
        setting("capability")
    ));
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("intent_states.rs"),
        code,
    )
    .unwrap();
}
