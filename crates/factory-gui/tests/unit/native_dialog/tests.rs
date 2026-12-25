#[test]
fn interaction_tests_never_execute_a_native_dialog() {
    super::spawn(|| panic!("Tests must not open operating-system dialogs"));
}
