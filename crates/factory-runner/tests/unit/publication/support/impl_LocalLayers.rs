impl LocalLayers {
    #[cfg(test)]
    fn rehearse_worktree_update(
        &self,
        target: &Path,
        directory: &Path,
        before_update: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let work = directory.join("checkout");
        fs::create_dir(&work)?;
        let index = directory.join("checkout-index");
        let git_dir = git(target, &["rev-parse", "--absolute-git-dir"])?;
        let work_path = git_path(&work)?;
        let index_path = git_path(&index)?;
        let env = [
            ("GIT_DIR", git_dir.as_str()),
            ("GIT_WORK_TREE", work_path.as_ref()),
            ("GIT_INDEX_FILE", index_path.as_ref()),
        ];
        git_env(
            &work,
            &[
                "-c",
                "core.splitIndex=false",
                "read-tree",
                &self.original_work,
            ],
            &env,
        )?;
        git_env(&work, &["checkout-index", "--all", "--index"], &env)?;
        before_update(&work)?;
        self.update_worktree(target, &work, &index)
    }
}
