use super::*;
use crate::checkout;

#[test]
fn repository_corruption_is_distinct_from_network_permissions_and_locks() {
    for message in ["fatal: bad object HEAD", "fatal: Not a valid commit name aaaa",
        "warning: unable to find all commit-graph files", "fatal: bad tree object aaaa",
        "remote: not our ref aaaa", "fatal: not a git repository"] {
        assert!(damaged_objects(message),"{message}");
    }
    for message in ["fatal: could not read Username", "fatal: Authentication failed",
        "fatal: Unable to create index.lock: File exists", "Failed to connect",
        "Permission denied", "fatal: could not parse config file"] {
        assert!(!damaged_objects(message),"{message}");
    }
}

fn repository() -> (tempfile::TempDir,String) {
    let dir=tempfile::tempdir().unwrap();
    let root=dir.path();
    checkout::prepare(root.to_str().unwrap(),"main").unwrap();
    std::fs::write(root.join("file"),"base").unwrap();
    checkout::git(root,&["add","."]).unwrap();
    checkout::git(root,&["-c","user.name=Test","-c","user.email=test@example.invalid",
        "commit","-m","base"]).unwrap();
    let head=checkout::current(root.to_str().unwrap()).unwrap().unwrap();
    (dir,head)
}

#[test]
fn verification_detects_missing_tree_even_when_commit_object_exists() {
    let (dir,head)=repository();
    let tree=checkout::git(dir.path(),&["rev-parse","HEAD^{tree}"]).unwrap();
    std::fs::remove_file(dir.path().join(".git/objects").join(&tree[..2]).join(&tree[2..])).unwrap();
    assert!(checkout::contains(dir.path().to_str().unwrap(),&head));
    assert!(verify(dir.path().to_str().unwrap(),&head).is_err());
}

#[test]
fn graph_rebuild_preserves_dirty_index_branch_and_files() {
    let (dir,head)=repository();
    let root=dir.path();
    std::fs::write(root.join("file"),"staged").unwrap();
    checkout::git(root,&["add","file"]).unwrap();
    std::fs::write(root.join("file"),"unstaged").unwrap();
    let index=std::fs::read(root.join(".git/index")).unwrap();
    checkout::git(root,&["config","core.commitGraph","false"]).unwrap();
    rebuild_graph(root.to_str().unwrap()).unwrap();
    verify(root.to_str().unwrap(),&head).unwrap();
    assert_eq!(std::fs::read(root.join(".git/index")).unwrap(),index);
    assert_eq!(std::fs::read_to_string(root.join("file")).unwrap(),"unstaged");
    assert_eq!(checkout::git(root,&["symbolic-ref","--short","HEAD"]).unwrap(),"main");
    assert_eq!(checkout::current(root.to_str().unwrap()).unwrap(),Some(head));
    assert_eq!(checkout::git(root,&["config","core.commitGraph"]).unwrap(),"false");
    assert!(root.join(".git/objects/info/commit-graphs/commit-graph-chain").is_file());
}

#[test]
fn shared_git_commands_support_long_runner_checkout_paths() {
    let dir=tempfile::tempdir().unwrap();
    let mut root=dir.path().to_path_buf();
    // Git for Windows cannot start in a root beyond MAX_PATH, but its object files may exceed it.
    let limit=if cfg!(windows) {210} else {300};
    while root.as_os_str().len()<=limit {root.push("runner-long-checkout-path");}
    std::fs::create_dir_all(&root).unwrap();
    let path=root.to_str().unwrap();
    checkout::prepare(path,"main").unwrap();
    checkout::git(&root,&["-c","user.name=Test","-c","user.email=test@example.invalid",
        "commit","--allow-empty","-m","base"]).unwrap();
    let head=checkout::current(path).unwrap().unwrap();
    rebuild_graph(path).unwrap();
    verify(path,&head).unwrap();
}
