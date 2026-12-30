use super::*;
use crate::checkout::git;

#[test]
fn local_transfer_fetches_only_the_approved_commit_without_files_branches_or_tags() {
    let temp=tempfile::tempdir().unwrap();
    let source=temp.path().join("source");
    let target=temp.path().join("target");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&target).unwrap();
    for path in [&source,&target] {
        git(path,&["init","-b","main"]).unwrap();
        git(path,&["-c","user.name=Test","-c","user.email=test@example.invalid",
            "commit","--allow-empty","-m","Initial"]).unwrap();
    }
    let before=git(&target,&["rev-parse","HEAD"]).unwrap();
    std::fs::write(source.join("finished.txt"),"Finished").unwrap();
    git(&source,&["add","."]).unwrap();
    git(&source,&["-c","user.name=Test","-c","user.email=test@example.invalid","commit","-m","Finished"]).unwrap();
    let oid=git(&source,&["rev-parse","HEAD"]).unwrap();
    std::fs::write(source.join("unfinished.txt"),"Not approved").unwrap();
    std::fs::write(target.join("user.txt"),"Keep").unwrap();
    let sources=vec![source.to_string_lossy().into_owned()];
    assert!(fetch_confirmed(target.to_str().unwrap(),&sources,&oid));
    assert_eq!(git(&target,&["rev-parse","HEAD"]).unwrap(),before);
    assert!(!target.join("finished.txt").exists());
    assert!(!target.join("unfinished.txt").exists());
    assert_eq!(std::fs::read_to_string(target.join("user.txt")).unwrap(),"Keep");
    assert!(git(&target,&["tag","--list"]).unwrap().is_empty());
    assert!(!fetch_confirmed(target.to_str().unwrap(),&sources,&"1".repeat(40)));
}
