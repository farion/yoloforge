use super::*;
use factory_core::FactorySkillRef;

#[test]
fn installs_an_immutable_version_outside_the_repository() {
    let temp = tempfile::tempdir().unwrap();
    let runtime = temp.path().canonicalize().unwrap();
    fs::create_dir_all(runtime.join("config/opencode/skills")).unwrap();
    let registration = runtime.join("registration.json");
    let mut bundle = FactorySkillBundle {
        reference: FactorySkillRef {
            id: "review".into(),
            version: 1,
        },
        name: "Review".into(),
        description: "Review checklists".into(),
        files: [
            (
                "SKILL.md".into(),
                "---\nname: Old\nlicense: MIT\n---\nRead refs.\n".into(),
            ),
            ("refs/review.md".into(), "References".into()),
        ]
        .into(),
    };
    let file = install(&registration, &bundle).unwrap();
    assert!(file.ends_with("yf-catalog-review-v1/SKILL.md"));
    assert_eq!(install(&registration, &bundle).unwrap(), file);
    let content = fs::read_to_string(file).unwrap();
    assert!(content.contains("name: Review") && content.contains("license: MIT"));
    bundle
        .files
        .insert("refs/review.md".into(), "Changed".into());
    assert!(install(&registration, &bundle).is_err());
    bundle.reference.version = 2;
    assert!(install(&registration, &bundle)
        .unwrap()
        .ends_with("yf-catalog-review-v2/SKILL.md"));
}
