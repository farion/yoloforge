#[test]
fn generated_ignored_build_outputs_are_removed_but_unknown_ignored_files_are_preserved() {
    let f = fixture();
    let path = &f.worktree.path;
    for (name, manifest) in [
        ("target", "Cargo.toml"),
        (".test-toolchain", "Cargo.toml"),
        ("android/.gradle", "android/settings.gradle.kts"),
        ("android/app/build", "android/app/build.gradle.kts"),
        ("node_modules", "package.json"),
        ("scripts/__pycache__", "scripts/tool.py"),
    ] {
        let manifest = path.join(manifest);
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(manifest, "manifest").unwrap();
        fs::create_dir_all(path.join(name)).unwrap();
        fs::write(
            path.join(name).join(if name.ends_with("__pycache__") {
                "tool.pyc"
            } else {
                "artifact"
            }),
            "generated",
        )
        .unwrap();
    }
    fs::write(
        path.join(".gitignore"),
        "target/\n.test-toolchain/\n.gradle/\nbuild/\nnode_modules/\n__pycache__/\n.env\n",
    )
    .unwrap();
    fs::write(path.join(".env"), "private").unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert_eq!(retained(&f, ".env"), "private");
    let dest = fs::read_dir(f.root.join(".retained"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read_dir(dest).unwrap().count(), 1);
    assert!(!path.exists());
}

#[test]
fn kotlin_build_caches_allow_cleanup_for_directory_and_sessions_only_ignore_rules() {
    for manifest in [
        "settings.gradle",
        "settings.gradle.kts",
        "build.gradle",
        "build.gradle.kts",
    ] {
        for ignored in ["android/.kotlin/", "android/.kotlin/sessions/"] {
            let f = fixture();
            let path = &f.worktree.path;
            fs::create_dir_all(path.join("android/.kotlin/sessions")).unwrap();
            fs::write(path.join("android").join(manifest), "// Gradle project").unwrap();
            fs::write(path.join(".gitignore"), format!("{ignored}\n.env\n")).unwrap();
            fs::write(
                path.join("android/.kotlin/sessions/kotlin-compiler.salive"),
                "generated",
            )
            .unwrap();
            fs::write(path.join(".env"), "private").unwrap();
            retire(&f.journal, &f.root, &f.worktree).unwrap();
            assert_eq!(retained(&f, ".env"), "private");
            let dest = fs::read_dir(f.root.join(".retained"))
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            assert!(!dest.join("android").exists(), "{manifest}: {ignored}");
            assert!(!path.exists(), "{manifest}: {ignored}");
        }
    }
}

#[test]
fn kotlin_named_user_directories_and_sessions_outside_kotlin_remain_protected() {
    for (directory, manifest, ignored) in [
        ("android/.kotlin/sessions", None, "android/.kotlin/"),
        (
            "android/.kotlin/sessions",
            None,
            "android/.kotlin/sessions/",
        ),
        (
            "android/sessions",
            Some("android/settings.gradle.kts"),
            "android/sessions/",
        ),
        (
            "android/.kotlin/notes",
            Some("android/settings.gradle.kts"),
            "android/.kotlin/sessions/",
        ),
    ] {
        let f = fixture();
        let path = &f.worktree.path;
        fs::create_dir_all(path.join(directory)).unwrap();
        if let Some(manifest) = manifest {
            fs::write(path.join(manifest), "// Gradle project").unwrap();
        }
        fs::write(path.join(".gitignore"), format!("{ignored}\n")).unwrap();
        fs::write(path.join(directory).join("user-notes"), "preserve").unwrap();
        cleanup_generated(path).unwrap();
        assert_eq!(
            fs::read_to_string(path.join(directory).join("user-notes")).unwrap(),
            "preserve"
        );
    }
}

#[test]
fn unknown_pycache_content_and_unconfigured_output_names_are_not_disposable() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::write(path.join(".gitignore"), "target/\n__pycache__/\n").unwrap();
    for name in ["target", "__pycache__"] {
        fs::create_dir(path.join(name)).unwrap();
        fs::write(path.join(name).join("user-notes"), "preserve").unwrap();
    }
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    for name in ["target", "__pycache__"] {
        assert_eq!(retained(&f, &format!("{name}/user-notes")), "preserve");
    }
}

#[test]
fn locked_worktree_keeps_generated_files_until_git_releases_it() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::write(path.join(".gitignore"), "target/\n").unwrap();
    fs::write(path.join("Cargo.toml"), "").unwrap();
    fs::create_dir(path.join("target")).unwrap();
    fs::write(path.join("target/output"), "busy").unwrap();
    git(
        &f.repository,
        &[
            "worktree",
            "lock",
            "--reason",
            "initializing",
            "--",
            &git_path(path).unwrap(),
        ],
    )
    .unwrap();
    let error = retire(&f.journal, &f.root, &f.worktree).unwrap_err();
    assert!(error.to_string().contains("Git-Worktree gesperrt"));
    assert!(path.join("target/output").is_file());
}

#[test]
fn empty_unregistered_directory_retires_without_removing_replacement_files() {
    let f = fixture();
    let path = &f.worktree.path;
    git_bulk(
        &f.repository,
        &["worktree", "remove", "--", &git_path(path).unwrap()],
    )
    .unwrap();
    fs::create_dir(path).unwrap();
    let file = path.join("keep.txt");
    fs::write(&file, "keep").unwrap();
    assert!(retire(&f.journal, &f.root, &f.worktree).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "keep");
    fs::remove_file(file).unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(!path.exists());
}

#[test]
fn missing_directory_cleanup_and_journal_retirement_survive_restart() {
    let f = fixture();
    let plan = crate::workspace::Plan {
        spec: serde_json::from_value(serde_json::json!({
            "project_id":f.worktree.candidate.project,
            "branch":format!("factory/{}",f.worktree.key),"base_branch":"main",
        }))
        .unwrap(),
        repository: f.repository.clone(),
        common_dir: f.repository.clone(),
        path: f.worktree.path.clone(),
        commit: f.head.clone(),
        ready: true,
    };
    f.journal
        .save_workspace_plan(&f.worktree.key, &plan)
        .unwrap();
    fs::remove_dir_all(&f.worktree.path).unwrap();
    assert_eq!(discover(&f.journal, &f.root).unwrap().len(), 1);
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(
        !f.journal
            .workspace_plan(&f.worktree.key)
            .unwrap()
            .unwrap()
            .ready
    );
    assert!(discover(&f.journal, &f.root).unwrap().is_empty());
}

#[test]
fn journaled_mapped_repository_and_previous_workspace_root_retire_only_the_owned_worktree() {
    let f = fixture();
    git_bulk(
        &f.repository,
        &["worktree", "remove", &git_path(&f.worktree.path).unwrap()],
    )
    .unwrap();
    let external = tempfile::tempdir().unwrap();
    let checkout = external.path().canonicalize().unwrap();
    git(&checkout, &["init", "-b", "main"]).unwrap();
    crate::project_sync::fetch(&checkout, &f.repository, &f.head).unwrap();
    git(&checkout, &["update-ref", "refs/heads/main", &f.head]).unwrap();
    git_bulk(
        &checkout,
        &[
            "worktree",
            "add",
            "-b",
            &format!("factory/{}", f.worktree.key),
            &git_path(&f.worktree.path).unwrap(),
            &f.head,
        ],
    )
    .unwrap();
    let common = crate::workspace::common_dir(&checkout).unwrap();
    let plan = crate::workspace::Plan {
        spec: serde_json::from_value(serde_json::json!({
            "project_id":f.worktree.candidate.project,
            "branch":format!("factory/{}",f.worktree.key),"base_branch":"main",
        }))
        .unwrap(),
        repository: checkout.clone(),
        common_dir: common,
        path: f.worktree.path.clone(),
        commit: f.head.clone(),
        ready: true,
    };
    f.journal
        .save_workspace_plan(&f.worktree.key, &plan)
        .unwrap();
    let new_root = f.root.join("new-workspace-root");
    fs::create_dir(&new_root).unwrap();
    let mut candidates = discover(&f.journal, &new_root).unwrap();
    assert_eq!(candidates.len(), 1);
    retire(&f.journal, &new_root, &candidates.pop_front().unwrap()).unwrap();
    assert!(!f.worktree.path.exists());
    assert!(
        checkout.join(".git").is_dir(),
        "The user-mapped repository is not disposable"
    );
    assert_eq!(git(&checkout, &["rev-parse", "main"]).unwrap(), f.head);
}

#[test]
fn assumed_unchanged_files_are_not_silently_deleted_by_clean_status() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::write(path.join("file"), "committed").unwrap();
    git(path, &["add", "file"]).unwrap();
    let tree = git(path, &["write-tree"]).unwrap();
    let oid = snapshot(path, &tree, &f.head).unwrap();
    git(path, &["reset", "--soft", &oid]).unwrap();
    git(path, &["update-index", "--assume-unchanged", "file"]).unwrap();
    fs::write(path.join("file"), "hidden edit").unwrap();
    assert!(git(path, &["status", "--porcelain"]).unwrap().is_empty());
    assert!(retire(&f.journal, &f.root, &f.worktree).is_err());
    assert_eq!(
        fs::read_to_string(path.join("file")).unwrap(),
        "hidden edit"
    );
}

#[test]
fn changed_lfs_asset_requires_lossless_checkout_before_retirement() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::write(path.join(".gitattributes"), "*.glb filter=asset\n").unwrap();
    fs::write(path.join("new mesh.glb"), "original").unwrap();
    git(path, &["config", "filter.asset.clean", "cat"]).unwrap();
    git(path, &["config", "filter.asset.smudge", "echo broken"]).unwrap();
    let error = working_tree(path, &f.root, &["new mesh.glb".into()]).unwrap_err();
    assert!(error.to_string().contains("bytegleich"), "{error:#}");
    assert_eq!(
        fs::read_to_string(path.join("new mesh.glb")).unwrap(),
        "original"
    );
    if git(path, &["lfs", "version"]).is_err() {
        return;
    }
    git(path, &["lfs", "install", "--local", "--skip-repo"]).unwrap();
    fs::write(path.join(".gitattributes"), "*.glb filter=lfs\n").unwrap();
    assert_eq!(check_retirement_filters(path).unwrap(), ["new mesh.glb"]);
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(!path.exists());
}

#[test]
fn unchanged_filtered_assets_allow_retirement_with_and_without_other_edits() {
    for edited in [false, true] {
        let f = fixture();
        let path = &f.worktree.path;
        fs::write(path.join(".gitattributes"), "*.glb filter=asset\n").unwrap();
        fs::write(path.join("mesh.glb"), "original").unwrap();
        git(path, &["add", "--all"]).unwrap();
        let head = snapshot(path, &git(path, &["write-tree"]).unwrap(), &f.head).unwrap();
        git(path, &["reset", "--soft", &head]).unwrap();
        git(path, &["config", "filter.asset.clean", "cat"]).unwrap();
        if edited {
            fs::write(path.join("notes"), "unfinished").unwrap();
        }
        retire(&f.journal, &f.root, &f.worktree).unwrap();
        assert!(!path.exists());
        assert_eq!(
            git(&f.repository, &["show", &format!("{head}:mesh.glb")]).unwrap(),
            "original"
        );
    }
}

#[test]
fn previous_outputs_and_intent_scratch_leave_attachments_and_other_workspaces_alone() {
    let f = fixture();
    let base = f.root.join(".retained/i12345678-abcdef");
    fs::create_dir(f.root.join(".ids")).unwrap();
    fs::write(f.root.join(".ids/12345678"), &f.worktree.key).unwrap();
    for file in [
        ".moebel/test.png",
        "sources/lisa/build/atlas.png",
        "sources/lisa/input/a",
        ".factory-inputs/edited",
        ".env",
    ] {
        fs::create_dir_all(base.join(file).parent().unwrap()).unwrap();
        fs::write(base.join(file), "data").unwrap();
    }
    let scratch = scratch_path(&f.worktree.path).unwrap();
    let mut args = f.args();
    args.managed_opencode = Some(f.root.join("managed-opencode.json"));
    args.opencode_registration = Some(f.root.join("registration.json"));
    let registry = f
        .root
        .join("config/opencode/yoloforge-build-cache/worktrees");
    fs::create_dir_all(&registry).unwrap();
    crate::managed_opencode::register_build_cache(
        &args,
        f.worktree.candidate.project,
        &f.worktree.path,
    )
    .unwrap();
    assert!(scratch.is_dir());
    let file = fs::read_dir(registry)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let entry: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(entry["scratch"], git_path(&scratch).unwrap().as_ref());
    let other = scratch_path(&f.root.join("other")).unwrap();
    for dir in [&scratch, &other] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("test"), "tmp").unwrap();
    }
    retention::cleanup_previous_outputs(&f.root).unwrap();
    assert!(base.join("sources/lisa/build/atlas.png").exists());
    let path = &f.worktree.path;
    fs::write(path.join(".gitignore"), "/.moebel/\n").unwrap();
    git(path, &["add", ".gitignore"]).unwrap();
    let head = snapshot(path, &git(path, &["write-tree"]).unwrap(), &f.head).unwrap();
    git(path, &["reset", "--soft", &head]).unwrap();
    retention::cleanup_previous_outputs(&f.root).unwrap();
    retention::remove_scratch(&f.worktree.path).unwrap();
    assert!(!scratch.exists());
    assert!(other.join("test").exists());
    assert!(!base.join(".moebel").exists());
    assert!(!base.join("sources/lisa/build").exists());
    for file in ["sources/lisa/input/a", ".factory-inputs/edited", ".env"] {
        assert_eq!(fs::read_to_string(base.join(file)).unwrap(), "data");
    }
}

#[test]
fn configured_filter_only_blocks_paths_it_transforms() {
    for staged in [false, true] {
        let f = fixture();
        let path = &f.worktree.path;
        fs::write(path.join(".gitattributes"), "*.bin filter=demo\n").unwrap();
        let draft = path.join(if cfg!(windows) {
            "draft with spaces.bin"
        } else {
            "draft\nwith spaces.bin"
        });
        fs::write(&draft, "original").unwrap();
        if staged {
            git(path, &["add", "--all"]).unwrap();
        }
        git(path, &["config", "filter.demo.clean", "false"]).unwrap();
        let error = retire(&f.journal, &f.root, &f.worktree)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("demo") && error.contains("with spaces.bin"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(&draft).unwrap(), "original");
        fs::write(path.join(".gitattributes"), "*.other filter=demo\n").unwrap();
        retire(&f.journal, &f.root, &f.worktree).unwrap();
        assert!(!path.exists());
    }
}

#[test]
fn committed_inputs_survive_clean_retirement_on_the_original_branch() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::create_dir(path.join(".factory-inputs")).unwrap();
    fs::write(path.join(".factory-inputs/original"), "private").unwrap();
    git(path, &["add", "--force", ".factory-inputs"]).unwrap();
    let head = snapshot(path, &git(path, &["write-tree"]).unwrap(), &f.head).unwrap();
    git(path, &["reset", "--soft", &head]).unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(!path.exists());
    assert_eq!(
        git(
            &f.repository,
            &[
                "show",
                &format!("factory/{}:.factory-inputs/original", f.worktree.key)
            ]
        )
        .unwrap(),
        "private"
    );
    assert!(git(
        &f.repository,
        &["for-each-ref", "refs/yoloforge/workspace-results"]
    )
    .unwrap()
    .is_empty());
}

#[test]
fn historical_build_outputs_and_mixed_directories_retire_in_one_pass() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::write(
        path.join(".gitignore"),
        "/.moebel/\n.build-cache/\ntarget/\nsources/*/build/*.log\nsources/*/build/*.png\n",
    )
    .unwrap();
    for file in [
        ".moebel/test.png",
        ".build-cache/output",
        "scripts/preflight.py",
        "crates/factory-runner/Cargo.toml",
        "target/.rustc_info.json",
        "sources/lisa/build/body.log",
        "sources/lisa/build/body.png",
        "sources/lisa/build/source",
        ".ruff_cache/.gitignore",
        ".ruff_cache/0.17.8/entry",
        ".ruff_cache/CACHEDIR.TAG",
    ] {
        fs::create_dir_all(path.join(file).parent().unwrap()).unwrap();
        fs::write(
            path.join(file),
            match file {
                ".ruff_cache/.gitignore" => "*",
                ".ruff_cache/CACHEDIR.TAG" => "Signature: 8a477f597d28d172789f06886806bc55\n",
                _ => "content",
            },
        )
        .unwrap();
    }
    let old = discover(&f.journal, &f.root).unwrap().pop_front().unwrap();
    retire(&f.journal, &f.root, &old).unwrap();
    assert!(discover(&f.journal, &f.root).unwrap().is_empty());
    assert!(!f.root.join(".retained").exists());
    let oid = git(
        &f.repository,
        &[
            "for-each-ref",
            "--format=%(objectname)",
            "refs/yoloforge/workspace-results",
        ],
    )
    .unwrap();
    assert_eq!(git(&f.repository,&["ls-tree","-r","--name-only",&oid]).unwrap(),
        ".gitignore\ncrates/factory-runner/Cargo.toml\nscripts/preflight.py\nsources/lisa/build/source");
}

#[test]
fn committed_inputs_do_not_block_unrelated_staged_and_unstaged_results() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::create_dir(path.join(".factory-inputs")).unwrap();
    fs::write(path.join(".factory-inputs/original"), "original").unwrap();
    git(path, &["add", "--force", ".factory-inputs"]).unwrap();
    let head = snapshot(path, &git(path, &["write-tree"]).unwrap(), &f.head).unwrap();
    git(path, &["reset", "--soft", &head]).unwrap();
    fs::write(path.join("source"), "staged").unwrap();
    git(path, &["add", "source"]).unwrap();
    fs::write(path.join("source"), "edited").unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    let refs = git(
        &f.repository,
        &[
            "for-each-ref",
            "--format=%(objectname)",
            "refs/yoloforge/workspace-results",
        ],
    )
    .unwrap();
    let mut contents = Vec::new();
    for oid in refs.lines() {
        assert_eq!(
            git(&f.repository, &["ls-tree", "-r", "--name-only", oid]).unwrap(),
            "source"
        );
        contents.push(git(&f.repository, &["show", &format!("{oid}:source")]).unwrap());
    }
    contents.sort();
    assert_eq!(contents, ["edited", "staged"]);
    assert!(!f.root.join(".retained").exists());
}

#[test]
fn ignored_factory_data_is_retained_automatically() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::write(path.join(".gitignore"), ".factory-data/\n").unwrap();
    let data = path.join(".factory-data");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("runner.sqlite3"), "private").unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(!path.exists());
    assert_eq!(retained(&f, ".factory-data/runner.sqlite3"), "private");
}

#[test]
fn staged_original_inputs_are_not_deleted_or_copied_into_result_snapshots() {
    let f = fixture();
    let inputs = f.worktree.path.join(".factory-inputs");
    fs::create_dir(&inputs).unwrap();
    fs::write(inputs.join("original"), "private").unwrap();
    git(&f.worktree.path, &["add", "--force", ".factory-inputs"]).unwrap();
    fs::write(inputs.join("original"), "edited").unwrap();
    retention::inputs(&f.worktree.path, true).unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(!f.worktree.path.exists());
    assert_eq!(fs::read_dir(f.root.join(".retained")).unwrap().count(), 2);
    assert_eq!(retained(&f, "index/.factory-inputs/original"), "private");
    assert_eq!(retained(&f, ".factory-inputs/original"), "edited");
    assert!(git(
        &f.repository,
        &["for-each-ref", "refs/yoloforge/workspace-results"]
    )
    .unwrap()
    .is_empty());
}

#[cfg(unix)]
#[test]
fn replaced_worktree_paths_are_never_removed() {
    let f = fixture();
    let outside = f.root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("file"), "preserve").unwrap();
    fs::remove_file(f.worktree.path.join(".git")).unwrap();
    fs::remove_dir(&f.worktree.path).unwrap();
    std::os::unix::fs::symlink(&outside, &f.worktree.path).unwrap();
    assert!(retire(&f.journal, &f.root, &f.worktree).is_err());
    assert_eq!(
        fs::read_to_string(outside.join("file")).unwrap(),
        "preserve"
    );
}

#[tokio::test]
async fn factory_denial_unavailability_and_local_stream_claims_never_delete_work() {
    use axum::{http::StatusCode, response::IntoResponse, routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    };
    let f = fixture();
    let allowed = Arc::new(AtomicU8::new(0));
    let state = allowed.clone();
    let router = Router::new().route(
        "/v1/runners/{runner}/worktree-cleanups/check",
        post(move |Json(input): Json<serde_json::Value>| {
            let state = state.clone();
            async move {
                match state.load(Ordering::SeqCst) {
                    2 => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                    value => Json(cleanup_decisions(&input, value == 1)).into_response(),
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let args = f.args();
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let reg = RegistrationId::new();
    let health = crate::health::Health::default();
    step(
        &client,
        &f.journal,
        &args,
        reg,
        &mut VecDeque::new(),
        &health,
        &BTreeMap::new(),
    )
    .await
    .unwrap();
    assert!(
        f.worktree.path.exists(),
        "Factory denied: active stream or Chat"
    );
    allowed.store(2, Ordering::SeqCst);
    let failed = step(
        &client,
        &f.journal,
        &args,
        reg,
        &mut VecDeque::new(),
        &health,
        &BTreeMap::new(),
    )
    .await;
    assert_eq!(retry_delay(&failed), Some(Duration::from_secs(30)));
    assert!(
        !health.issues().is_empty(),
        "Failed cleanup remains visible and retryable"
    );
    assert!(
        f.worktree.path.exists(),
        "No Factory connection never grants deletion"
    );
    allowed.store(1, Ordering::SeqCst);
    let claim = f
        .journal
        .claim(Some(f.worktree.candidate.stream), CommandId::new())
        .unwrap();
    step(
        &client,
        &f.journal,
        &args,
        reg,
        &mut VecDeque::new(),
        &health,
        &BTreeMap::new(),
    )
    .await
    .unwrap();
    assert!(
        f.worktree.path.exists(),
        "Local execution still owns the stream"
    );
    drop(claim);
    step(
        &client,
        &f.journal,
        &args,
        reg,
        &mut VecDeque::new(),
        &health,
        &BTreeMap::new(),
    )
    .await
    .unwrap();
    assert!(!f.worktree.path.exists());
    assert!(health.issues().is_empty());
    server.abort();
}
