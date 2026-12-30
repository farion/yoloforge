use anyhow::Result;
use factory_core::{ProjectId, RunnerId};
pub(crate) use factory_platform::runner_paths::{compact, reserve};
use std::path::{Path, PathBuf};

pub fn group(root: &Path, category: &str) -> PathBuf {
    root.join(if compact(root) {
        match category {
            ".project-main" => "p",
            ".project-sync" => "g",
            ".repositories" => "m",
            ".checkpoint-inbox" => "n",
            ".checkpoint-repositories" => "q",
            ".r" => "r",
            ".project-releases" => "l",
            ".checkpoints" => "k",
            "project-automation" => "a",
            ".build-cache" => "b",
            "archive-blobs" => "h",
            other => other,
        }
    } else {
        category
    })
}

pub fn name(root: &Path, id: impl ToString) -> Result<String> {
    let id = id.to_string();
    if compact(root) {
        reserve(root, &id)
    } else {
        Ok(id)
    }
}

pub fn main(root: &Path, project: ProjectId) -> Result<PathBuf> {
    Ok(group(root, ".project-main").join(name(root, project)?))
}

pub fn repositories(root: &Path, project: ProjectId) -> Result<PathBuf> {
    Ok(group(root, ".repositories").join(name(root, project)?))
}

pub fn intent(root: &Path, key: &str) -> Result<PathBuf> {
    if compact(root) {
        Ok(root.join(format!("i{}", reserve(root, key)?)))
    } else {
        Ok(root.join(key.replace("-epoch-", "e").replace('-', "")))
    }
}

pub fn project(root: &Path, path: &Path) -> Result<Option<ProjectId>> {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Ok(None);
    };
    if !compact(root) {
        return Ok(name.parse().ok());
    }
    let owner = root.join(".ids").join(name);
    if !owner.try_exists()? {
        return Ok(None);
    }
    Ok(Some(std::fs::read_to_string(owner)?.parse()?))
}

pub fn runtime(journal: &Path, runner: RunnerId) -> Result<PathBuf> {
    if cfg!(windows) {
        return Ok(factory_platform::runner_paths::root(runner)?.join("o"));
    }
    Ok(journal
        .parent()
        .unwrap_or(Path::new("."))
        .join(format!("opencode-{runner}")))
}
