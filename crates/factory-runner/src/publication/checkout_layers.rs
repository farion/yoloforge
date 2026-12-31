use super::*;

pub(super) fn tracked_checkout_layers(
    target: &Path,
    parent: &str,
) -> Result<(String, String, String)> {
    let work = git(target, &["stash", "create", "Factory checkout preview"])?;
    if work.is_empty() {
        let tree = git(target, &["rev-parse", &format!("{parent}^{{tree}}")])?;
        return Ok((tree.clone(), tree, work));
    }
    ensure!(
        git(target, &["rev-parse", &format!("{work}^1")])? == parent,
        "Der Zielcommit hat sich während der Vorschau geändert."
    );
    let index = git(target, &["rev-parse", &format!("{work}^2^{{tree}}")])?;
    let work_tree = git(target, &["rev-parse", &format!("{work}^{{tree}}")])?;
    Ok((index, work_tree, work))
}

impl LocalLayers {
    pub(super) fn boundary(
        &self,
        parent: &str,
        reviewed: &str,
        head: &str,
        index: &str,
        work: &str,
    ) -> CheckoutBoundary {
        if head == reviewed && index == self.staged && work == self.unstaged {
            CheckoutBoundary::Published
        } else if head != parent {
            CheckoutBoundary::Diverged
        } else if index == self.original_index && work == self.original_work {
            CheckoutBoundary::Original
        } else if index == self.staged && work == self.unstaged {
            CheckoutBoundary::IndexApplied
        } else if index == self.original_index && work == self.unstaged {
            CheckoutBoundary::WorkApplied
        } else {
            CheckoutBoundary::Diverged
        }
    }

    pub(super) fn recheck(&self, target: &Path, parent: &str, reviewed: &str) -> Result<()> {
        let head = git(target, &["rev-parse", "HEAD"])?;
        let (index, work, _) = tracked_checkout_layers(target, parent)?;
        ensure!(self.boundary(parent, reviewed, &head, &index, &work) == CheckoutBoundary::Original,
            "Index oder Arbeitsdateien haben sich seit der Git-Vorschau geändert. Factory muss neu prüfen.");
        Ok(())
    }

    /// Build both candidate indexes using Git, without opening the real index
    /// for writing. Verify that each candidate index reproduces its tree
    /// before the publication touches local files.
    pub(super) fn prepare_indexes(&self, target: &Path) -> Result<tempfile::TempDir> {
        let directory = tempfile::tempdir()?;
        for (name, tree) in [("staged", &self.staged), ("working", &self.unstaged)] {
            let index = directory.path().join(name);
            let index_path = git_path(&index)?;
            let env = [("GIT_INDEX_FILE", index_path.as_ref())];
            git_env(
                target,
                &["-c", "core.splitIndex=false", "read-tree", tree],
                &env,
            )?;
            ensure!(
                git_env(target, &["write-tree"], &env)? == *tree,
                "Der vorbereitete Git-Index stimmt nicht mit der Vorschau überein."
            );
        }
        Ok(directory)
    }

    /// Update a worktree using a separate index seeded from the expected
    /// working files, not from the user's staged tree. Unlike a forced
    /// checkout, the two-tree update checks affected files before writing.
    pub(super) fn update_worktree(&self, target: &Path, work: &Path, index: &Path) -> Result<()> {
        let index_path = git_path(&index)?;
        let git_dir = git(target, &["rev-parse", "--absolute-git-dir"])?;
        let work_path = git_path(&work)?;
        let env = [
            ("GIT_DIR", git_dir.as_str()),
            ("GIT_WORK_TREE", work_path.as_ref()),
            ("GIT_INDEX_FILE", index_path.as_ref()),
        ];
        let read = |args: &[&str]| git_env(&work, args, &env);
        read(&[
            "-c",
            "submodule.recurse=false",
            "read-tree",
            "-m",
            "-u",
            &self.original_work,
            &self.unstaged,
        ])?;
        ensure!(
            read(&["write-tree"])? == self.unstaged,
            "Git hat beim Probelauf nicht den vorgesehenen Arbeitsstand hergestellt."
        );
        ensure!(
            read(&["diff-files", "--name-only", "--"])?.is_empty(),
            "Arbeitsdateien weichen nach dem Git-Probelauf vom vorgesehenen Stand ab."
        );
        Ok(())
    }

    pub(super) fn apply(&self, target: &Path, plan: &Plan, indexes: &Path) -> Result<()> {
        use std::io::Write;
        let branch = format!("refs/heads/{}", plan.branch);
        git(
            target,
            &["merge-base", "--is-ancestor", &plan.parent, &plan.commit],
        )?;
        ensure!(
            git(target, &["ls-files", "-v"])?
                .lines()
                .all(|line| line.starts_with("H ")),
            "Der lokale Index verwendet spezielle Einträge; keine automatische Aktualisierung."
        );
        let index = PathBuf::from(git(
            target,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )?);
        let lock = index.with_file_name("index.lock");
        let (mut unlock, mut file) = lock_checkout_index(&lock)?;
        target_at(target, &plan.branch, &plan.parent)?;
        // Snapshot through a copy: stash create may refresh its index.
        let check = indexes.join("check");
        fs::copy(&index, &check)?;
        let check_path = git_path(&check)?;
        let env = [("GIT_INDEX_FILE", check_path.as_ref())];
        let original = git_env(
            target,
            &["stash", "create", "Factory checkout verification"],
            &env,
        )?;
        ensure!(
            !original.is_empty()
                && git(target, &["rev-parse", &format!("{original}^2^{{tree}}")])?
                    == self.original_index
                && git(target, &["rev-parse", &format!("{original}^{{tree}}")])?
                    == self.original_work,
            "Lokale Änderungen haben sich seit der Vorschau geändert; Factory prüft erneut."
        );
        let working = indexes.join("original-working");
        let working_path = git_path(&working)?;
        let env = [("GIT_INDEX_FILE", working_path.as_ref())];
        git_env(
            target,
            &[
                "-c",
                "core.splitIndex=false",
                "read-tree",
                &self.original_work,
            ],
            &env,
        )?;
        git_env(target, &["update-index", "--refresh"], &env)?;
        file.write_all(&fs::read(indexes.join("staged"))?)?;
        file.sync_all()?;
        drop(file);
        self.update_worktree(target, target, &working)?;
        target_at(target, &plan.branch, &plan.parent)?;
        fs::rename(&lock, &index)?;
        // Do not unlink another Git process's lock after the rename.
        unlock.path = None;
        git(target, &["update-ref", &branch, &plan.commit, &plan.parent])?;
        Ok(())
    }
}

pub(super) fn preview_local_layers(
    target: &Path,
    parent: &str,
    reviewed: &str,
) -> Result<LocalLayers> {
    safe_checkout_filters(target)?;
    ensure!(
        git(target, &["ls-files", "--unmerged"])?.is_empty(),
        "Der lokale Index enthält bereits ungelöste Konflikte."
    );
    // `stash create` does not capture untracked or ignored files. Never
    // describe the preview as clean when one would be overwritten by checkout.
    let new_paths = git(
        target,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            parent,
            reviewed,
            "--",
        ],
    )?;
    for path in new_paths.split_terminator('\0') {
        // Include ignored files, but do not enumerate unrelated ignored
        // directories (e.g. the entire Cargo build tree). --directory also
        // bounds output when a directory obstructs an incoming file.
        let pathspec = format!(":(literal,icase){path}");
        let obstruction = git(
            target,
            &["ls-files", "--others", "--directory", "-z", "--", &pathspec],
        )?;
        ensure!(
            obstruction.is_empty(),
            "Konflikt mit einer nicht getrackten Datei: {path:?}"
        );
        for ancestor in Path::new(path)
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            if fs::symlink_metadata(target.join(ancestor)).is_ok_and(|m| !m.is_dir()) {
                let ancestor = ancestor.to_str().context("Invalid checkout path")?;
                ensure!(
                    !git(
                        target,
                        &["--literal-pathspecs", "ls-files", "-z", "--", ancestor]
                    )?
                    .is_empty(),
                    "Konflikt mit einer nicht getrackten Datei: {ancestor:?}"
                );
            }
        }
    }
    // `stash create` creates objects only; unlike `stash push` it does not
    // clean the working tree or move the shared stash ref.
    let (original_index, original_work, work) = tracked_checkout_layers(target, parent)?;
    let reviewed_tree = || git(target, &["rev-parse", &format!("{reviewed}^{{tree}}")]);
    if work.is_empty() {
        let tree = reviewed_tree()?;
        return Ok(LocalLayers {
            original_index,
            original_work,
            staged: tree.clone(),
            unstaged: tree,
        });
    }
    let index = git(target, &["rev-parse", &format!("{work}^2")])?;
    let merge_layer = |base: &str, new_base: &str, local: &str, layer: &str| -> Result<String> {
        let (clean, output) = workspace::merge_tree(target, base, new_base, local)?;
        if !clean {
            let paths = output
                .lines()
                .skip(1)
                .take(4)
                .collect::<Vec<_>>()
                .join(", ");
            anyhow::bail!("Konflikt in {layer}: {paths}");
        }
        Ok(output
            .lines()
            .next()
            .context("Git hat keinen Ergebnisbaum geliefert")?
            .to_owned())
    };
    let staged = merge_layer(parent, reviewed, &index, "gestagten Änderungen")?;
    // merge-tree expects commits as inputs. This temporary commit has no ref
    // on main and contains only the staged preview, not a publication result.
    let staged_base = managed_commit(
        target,
        &[
            "commit-tree",
            &staged,
            "-p",
            reviewed,
            "-m",
            "Factory staged checkout preview",
        ],
    )?;
    let unstaged = merge_layer(&index, &staged_base, &work, "ungestagten Änderungen")?;
    Ok(LocalLayers {
        original_index,
        original_work,
        staged,
        unstaged,
    })
}

pub(crate) fn configured_filters(target: &Path) -> Result<Vec<String>> {
    Ok(git(target, &["config", "--list", "--name-only"])?
        .lines()
        .filter_map(|key| key.strip_prefix("filter.")?.rsplit_once('.'))
        .filter(|(_, key)| matches!(*key, "clean" | "smudge" | "process"))
        .map(|(name, _)| name.to_owned())
        .collect())
}

pub(crate) fn safe_checkout_filters(target: &Path) -> Result<()> {
    ensure!(
        configured_filters(target)?.is_empty(),
        "Lokaler Checkout verwendet Git-Filter; automatische Übernahme nicht möglich."
    );
    Ok(())
}
