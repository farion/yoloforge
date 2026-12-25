use super::*;

#[test]
fn file_and_folder_import_use_yaml_metadata_not_the_folder_name() {
    let dir = tempfile::tempdir().unwrap();
    let markdown = "\u{feff}---\r\nname: my-skill\r\ndescription: >-\r\n  First line.\r\n  Second line.\r\nmetadata:\r\n  version: 1\r\n---\r\n# Body\r\n";
    let path = dir.path().join("SKILL.md");
    fs::write(&path, markdown).unwrap();
    fs::write(dir.path().join("reference.md"), "Reference").unwrap();

    for (path, folder, count) in [(path, false, 1), (dir.path().to_path_buf(), true, 2)] {
        let picked = read_choice(path, folder).unwrap();
        assert_eq!(picked.metadata.name, "my-skill");
        assert_eq!(picked.metadata.description, "First line. Second line.");
        assert_eq!(picked.files["SKILL.md"], markdown);
        assert_eq!(picked.files.len(), count);
    }
}

#[test]
fn missing_or_invalid_metadata_is_rejected() {
    for markdown in [
        "# No metadata",
        "---\nname: my-skill\n---\n",
        "---\nname: My Skill\ndescription: Example\n---\n",
        "---\nname: my-skill\ndescription: ''\n---\n",
        "---\nname: my-skill\ndescription: Example\n",
    ] {
        assert!(skill_metadata(markdown).is_none(), "{markdown}");
    }
}
