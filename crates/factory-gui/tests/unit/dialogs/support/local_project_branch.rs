/// Read only: preparing or creating a missing repository remains a runner job.
#[cfg(test)]
fn local_project_branch(path: &str) -> Result<String, String> {
    if path.len() > 2048 || path.chars().any(char::is_control) {
        return Err(
            crate::tr!("Der lokale Pfad ist zu lang oder enthält ungültige Zeichen.").into(),
        );
    }
    let path = std::path::Path::new(path);
    if !path.is_absolute() {
        return Err(crate::tr!("Bitte einen absoluten lokalen Pfad angeben.").into());
    }
    let metadata = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok("main".into()),
        Ok(meta) if path.is_dir() => meta,
        _ => return Err(crate::tr!("Der lokale Pfad muss ein Ordner sein.").into()),
    };
    let mut entries = std::fs::read_dir(path)
        .map_err(|_| crate::tr!("Der lokale Ordner kann nicht gelesen werden."))?;
    if entries
        .next()
        .transpose()
        .map_err(|_| crate::tr!("Der lokale Ordner kann nicht gelesen werden."))?
        .is_none()
    {
        if !metadata.is_dir() {
            return Err(crate::tr!(
                "Bitte den leeren Ordner direkt statt über einen Link angeben."
            )
            .into());
        }
        return Ok("main".into());
    }
    if !path.join(".git").exists() {
        return Err(crate::tr!("Der Ordner ist nicht leer und enthält kein Git-Repository. Bitte einen leeren Ordner wählen.").into());
    }
    let run_git = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        if let Some(parent) = path.parent() {
            command.env("GIT_CEILING_DIRECTORIES", parent);
        }
        command.arg("-C").arg(path).args(args).output()
    };
    let branch = run_git(&["symbolic-ref", "--quiet", "HEAD"]).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            crate::tr!("Git wurde nicht gefunden. Bitte Git installieren und die App neu starten.")
        } else {
            crate::tr!("Git konnte nicht gestartet werden.")
        }
    })?;
    let branch = if branch.status.success() {
        String::from_utf8(branch.stdout).ok()
    } else {
        None
    };
    if let Some(branch) = branch
        .as_deref()
        .and_then(|branch| branch.trim_end().strip_prefix("refs/heads/"))
    {
        if !run_git(&["rev-parse", "--verify", "HEAD^{commit}"])
            .is_ok_and(|out| out.status.success())
        {
            return Err(crate::tr!("Der ausgecheckte Branch hat keinen gültigen Commit.").into());
        }
        Ok(branch.into())
    } else {
        Err(crate::tr!("Git konnte keinen ausgecheckten Branch lesen. Bitte den Branch und den Zugriff auf das Repository prüfen.").into())
    }
}
