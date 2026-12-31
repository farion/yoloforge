use super::*;

#[test]
fn auto_resolves_german_and_falls_back_to_english() {
    for locale in ["de", "de_DE.UTF-8", "de-CH", "DE_at@euro"] {
        assert_eq!(Language::Auto.resolve(locale), Language::German);
    }
    for locale in ["", "C", "POSIX", "en_US.UTF-8", "fr-FR", "den"] {
        assert_eq!(Language::Auto.resolve(locale), Language::English);
    }
    assert_eq!(Language::English.resolve("de"), Language::English);
    assert_eq!(Language::German.resolve("en"), Language::German);
}

#[test]
fn missing_preference_defaults_to_auto_and_round_trips() {
    let settings: crate::persistence::Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.language, Language::Auto);
    for language in Language::ALL {
        let json = serde_json::to_string(&language).unwrap();
        assert_eq!(serde_json::from_str::<Language>(&json).unwrap(), language);
    }
}

#[test]
fn catalog_is_complete_and_uses_intent_terminology() {
    assert!(CATALOG.len() > 700);
    for (key, de, en) in CATALOG {
        assert!(
            !de.is_empty() && !en.is_empty(),
            "missing translation: {key}"
        );
        assert!(!de.contains("Aufgabe"), "old terminology: {key}");
        assert!(!en.contains("Aufgabe"), "old terminology: {key}");
    }
}

#[test]
fn language_switch_changes_static_and_formatted_text() {
    set_language(Language::German);
    assert_eq!(crate::tr!("Speichern"), "Speichern");
    assert_eq!(crate::tr!("Aufgabe {id}", id = 42), "Intent 42");
    set_language(Language::English);
    assert_eq!(crate::tr!("Speichern"), "Save");
    assert_eq!(crate::tr!("Aufgabe {id}", id = 42), "Intent 42");
}

#[test]
fn sidebar_rail_actions_are_localized_in_both_languages() {
    for (language, collapse, expand, switch) in [
        (
            Language::German,
            "Menü einklappen",
            "Menü ausklappen",
            "Projekt wechseln: Test",
        ),
        (
            Language::English,
            "Collapse menu",
            "Expand menu",
            "Switch project: Test",
        ),
    ] {
        set_language(language);
        assert_eq!(crate::tr!("Menü einklappen"), collapse);
        assert_eq!(crate::tr!("Menü ausklappen"), expand);
        assert_eq!(crate::tr!("Projekt wechseln: {}", "Test"), switch);
    }
}

#[test]
fn release_catalog_supports_labels_and_formatting_in_both_languages() {
    set_language(Language::German);
    assert_eq!(label("New release"), "Neues Release");
    assert_eq!(
        crate::tr!("Checkout beim Start: {}", "abc"),
        "Checkout beim Start: abc"
    );
    set_language(Language::English);
    assert_eq!(label("Neues Release"), "New release");
    assert_eq!(
        crate::tr!("Checkout beim Start: {}", "abc"),
        "Checkout at start: abc"
    );
}
