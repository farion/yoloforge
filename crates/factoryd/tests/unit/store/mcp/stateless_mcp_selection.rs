use super::*;

#[test]
fn new_command_resolves_selected_remote_after_rotation_without_changing_live_grants() {
    let old = RemoteMcpRef {
        id: "remote".into(),
        name: "OpenArt".into(),
        revision: Revision(3),
    };
    let selected = McpProfile {
        remote: vec![old.clone()],
        ..Default::default()
    };
    let current = RemoteMcp {
        reference: RemoteMcpRef {
            revision: Revision(4),
            ..old.clone()
        },
        url: "https://example.invalid/mcp".into(),
        auth: RemoteMcpAuth::None,
        has_key: false,
    };
    let local = LocalMcpCatalog {
        revision: Revision(0),
        entries: vec![],
    };
    let resolve = |grants: &ProjectLocalMcps, entries: &[RemoteMcp]| {
        filter_runtime_profile(&selected, grants, &local, entries, RunnerId::new())
    };
    assert_eq!(
        resolve(&grants(), std::slice::from_ref(&current)).remote,
        [current.reference.clone()]
    );
    assert_eq!(selected.remote, [old]);
    assert!(resolve(&grants(), &[]).is_empty());
    let mut revoked = grants();
    revoked.optional.clear();
    assert!(resolve(&revoked, &[current]).is_empty());
}

#[test]
fn stateless_local_catalog_accepts_windows_and_unix_runner_commands() {
    let runner = RunnerId::new();
    let mut entries = vec![
        LocalMcp {
            id: "blender-windows".into(),
            name: "BlenderWindows".into(),
            command: vec![
                r"C:\Users\reinh\.local\bin\uvx.exe".into(),
                "mcp-for-blender".into(),
            ],
            all_runners: false,
            runners: vec![runner, runner],
            excluded_runners: vec![],
        },
        LocalMcp {
            id: "blender-linux".into(),
            name: "BlenderLaptop".into(),
            command: vec![
                "/home/reinh/.local/bin/uvx".into(),
                "mcp-for-blender".into(),
            ],
            all_runners: false,
            runners: vec![RunnerId::new()],
            excluded_runners: vec![],
        },
    ];
    let commands = entries
        .iter()
        .map(|entry| entry.command.clone())
        .collect::<Vec<_>>();
    let ids = normalize_local_entries(&mut entries).unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(entries[0].runners, [runner]);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.command.clone())
            .collect::<Vec<_>>(),
        commands
    );
    for path in ["uvx", r"C:uvx.exe", r"\tools\uvx.exe", ""] {
        entries[0].command[0] = path.into();
        assert!(normalize_local_entries(&mut entries).is_err(), "{path}");
    }
}

#[test]
fn unavailable_required_and_optional_tools_are_skipped_individually() {
    let runner = RunnerId::new();
    let local = |id: &str, enabled| LocalMcp {
        id: id.into(),
        name: id.into(),
        command: vec!["/missing/program".into()],
        all_runners: enabled,
        runners: vec![],
        excluded_runners: vec![],
    };
    let selected = McpProfile {
        local: vec![
            local("required", false),
            local("available", true),
            local("revoked", true),
            local("removed", true),
        ],
        remote: vec![],
    };
    let grants = ProjectLocalMcps {
        revision: Revision(0),
        required: ids(&["required", "removed"]),
        optional: ids(&["available"]),
    };
    let catalog = LocalMcpCatalog {
        revision: Revision(0),
        entries: selected.local[..3].to_vec(),
    };
    let profile = filter_runtime_profile(&selected, &grants, &catalog, &[], runner);
    assert_eq!(profile.local, vec![local("available", true)]);
    // A missing executable is handled by the background transport, never
    // by rejecting this execution profile or choosing another runner.
    assert_eq!(profile.local[0].command, ["/missing/program"]);
    let empty = filter_runtime_profile(
        &selected,
        &grants,
        &LocalMcpCatalog {
            revision: Revision(1),
            entries: vec![],
        },
        &[],
        runner,
    );
    assert!(empty.is_empty());
}

#[test]
fn runner_misses_only_the_mcps_it_would_not_be_handed() {
    let [with, without] = [RunnerId::new(), RunnerId::new()];
    let local = |id: &str, runners: Vec<RunnerId>| LocalMcp {
        id: id.into(),
        name: id.into(),
        command: vec![],
        all_runners: false,
        runners,
        excluded_runners: vec![],
    };
    let pinned = McpProfile {
        local: vec![
            local("blender", vec![with]),
            local("shared", vec![with, without]),
            local("revoked", vec![with]),
        ],
        remote: vec![],
    };
    let grants = ProjectLocalMcps {
        revision: Revision(0),
        required: vec![],
        optional: ids(&["blender", "shared"]),
    };
    let catalog = LocalMcpCatalog {
        revision: Revision(0),
        entries: pinned.local.clone(),
    };
    // A revoked MCP is handed to no runner and so prefers none.
    assert_eq!(
        missing(&pinned, &grants, &catalog, &[with, without]),
        BTreeMap::from([(with, 1), (without, 2)])
    );
}

#[test]
fn stateless_chat_title_keeps_text_preference_until_an_mcp_answer_exists() {
    let title = Some("Render in Blender");
    let empty = BTreeSet::new();
    let request = Some("title-mcps-v1:example");
    assert_eq!(title_inference(title, None, &empty), None);
    assert_eq!(
        title_inference(title, Some("title-only:example"), &empty),
        None
    );
    assert_eq!(title_inference(None, request, &empty), None);
    assert_eq!(title_inference(title, request, &empty), Some(&empty));
}

#[test]
fn stateless_only_inferred_or_named_mcps_are_needed() {
    let local = |id: &str, name: &str| LocalMcp {
        id: id.into(),
        name: name.into(),
        command: vec![],
        all_runners: true,
        runners: vec![],
        excluded_runners: vec![],
    };
    let needed = |inferred: Option<&[&str]>, text: &str| {
        let mut pinned = McpProfile {
            local: vec![
                local("blender-mcp", "Blender MCP"),
                local("a1", "Chrome DevTools"),
                local("mcp-server", "MCP Server"),
                local("unity", "Unity"),
            ],
            remote: vec![],
        };
        let grants = ProjectLocalMcps {
            revision: Revision(0),
            required: ids(&["unity"]),
            optional: ids(&["blender-mcp", "a1", "mcp-server"]),
        };
        let inferred = inferred.map(|entries| entries.iter().map(|id| (*id).to_owned()).collect());
        keep_needed(&mut pinned, &grants, inferred.as_ref(), text);
        pinned
            .local
            .into_iter()
            .map(|entry| entry.id)
            .collect::<Vec<_>>()
    };
    assert!(needed(None, "Fix the login").is_empty());
    assert_eq!(needed(None, "Render the logo in BLENDER."), ["blender-mcp"]);
    assert_eq!(
        needed(None, "Open chrome-devtools, then Unity"),
        ["a1", "unity"]
    );
    // Whole words in order only; the generic part of a name is no name.
    assert!(needed(None, "Replace the blenders, Chrome and the mcp server").is_empty());
    // The Orchestrator's answer replaces the look at the text, also when it is empty.
    assert!(needed(Some(&[]), "Correct the Blender docs").is_empty());
    assert_eq!(needed(Some(&["a1"]), "Correct the Blender docs"), ["a1"]);
    // It is never offered the historical required MCPs, so the text still decides on those.
    assert_eq!(needed(Some(&[]), "Build the Unity scene"), ["unity"]);
}

#[test]
fn historical_required_mcp_can_be_omitted_for_automatic_recovery() {
    let mut profile = McpProfile {
        local: vec![LocalMcp {
            id: "required".into(),
            name: "Required".into(),
            command: vec![],
            all_runners: true,
            runners: vec![],
            excluded_runners: vec![],
        }],
        remote: vec![RemoteMcpRef {
            id: "remote".into(),
            name: "Remote".into(),
            revision: Revision(1),
        }],
    };
    omit(&mut profile, "required");
    assert!(profile.local.is_empty());
    assert_eq!(profile.remote.len(), 1);
    omit(&mut profile, "remote");
    assert!(profile.is_empty());
}

fn grants() -> ProjectLocalMcps {
    ProjectLocalMcps {
        revision: Revision(2),
        required: vec!["required".into()],
        optional: vec!["local".into(), "remote".into()],
    }
}

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).into()).collect()
}

#[test]
fn promoted_optional_is_required_exactly_once() {
    assert_eq!(
        selected_ids(&grants(), &ids(&["required", "remote"])).unwrap(),
        ids(&["remote", "required"])
    );
    assert_eq!(
        reconcile_optional(&grants(), &ids(&["required", "remote"]), &[]).unwrap(),
        ids(&["remote"])
    );
}

#[test]
fn revoked_persisted_selection_does_not_block_saving() {
    let previous = ids(&["revoked", "required", "local"]);
    assert_eq!(
        reconcile_optional(&grants(), &previous, &previous).unwrap(),
        ids(&["local"])
    );
    assert_eq!(
        reconcile_optional(&grants(), &ids(&["revoked", "remote"]), &previous).unwrap(),
        ids(&["remote"])
    );
}

#[test]
fn revoked_selection_is_not_replaced_by_new_optional_defaults() {
    let previous = ids(&["revoked"]);
    assert!(reconcile_optional(&grants(), &previous, &previous)
        .unwrap()
        .is_empty());
    assert!(reconcile_optional(&grants(), &[], &previous)
        .unwrap()
        .is_empty());
    assert_eq!(selected_ids(&grants(), &[]).unwrap(), ids(&["required"]));
}

#[test]
fn unauthorized_mcp_is_skipped_without_blocking_the_request() {
    let previous = ids(&["revoked"]);
    assert!(reconcile_optional(&grants(), &ids(&["foreign"]), &previous)
        .unwrap()
        .is_empty());
    assert_eq!(
        selected_ids(&grants(), &ids(&["foreign", "local"])).unwrap(),
        ids(&["local", "required"])
    );
}

#[test]
fn duplicate_selections_do_not_block_execution() {
    for id in ["required", "local"] {
        let selected = selected_ids(&grants(), &ids(&[id, id])).unwrap();
        assert_eq!(
            selected.iter().filter(|value| value.as_str() == id).count(),
            1
        );
    }
}

#[test]
fn new_intent_keeps_all_optional_defaults() {
    let grants = grants();
    assert_eq!(
        reconcile_optional(&grants, &grants.optional, &[]).unwrap(),
        grants.optional
    );
}
