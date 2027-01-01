use super::*;

#[test]
fn stateless_sql_programming_errors_are_bugs_not_transient_waits_or_user_input_errors() {
    for code in [
        SqlState::AMBIGUOUS_PARAMETER,
        SqlState::DATATYPE_MISMATCH,
        SqlState::UNDEFINED_COLUMN,
        SqlState::UNDEFINED_TABLE,
        SqlState::SYNTAX_ERROR,
        SqlState::INTERNAL_ERROR,
    ] {
        assert!(sql_is_bug(&code), "{code:?}");
    }
    for code in [
        SqlState::CONNECTION_FAILURE,
        SqlState::T_R_DEADLOCK_DETECTED,
        SqlState::T_R_SERIALIZATION_FAILURE,
        SqlState::LOCK_NOT_AVAILABLE,
        SqlState::UNIQUE_VIOLATION,
        SqlState::INVALID_TEXT_REPRESENTATION,
        SqlState::QUERY_CANCELED,
        SqlState::INSUFFICIENT_PRIVILEGE,
    ] {
        assert!(!sql_is_bug(&code), "{code:?}");
    }
}

#[test]
fn stateless_database_bug_details_identify_the_fix_instead_of_waiting_for_a_runner() {
    let error = StoreError::DatabaseBug {
        code: "42P08".into(),
        message: "inconsistent types deduced for parameter $4".into(),
    };
    let detail = error.bug_detail().unwrap();
    for expected in [
        "Bug erkannt",
        "42P08",
        "inconsistent types deduced for parameter $4",
        "Softwarefehler muss behoben werden",
        "Wiederaufnahme erfolgt automatisch",
    ] {
        assert!(detail.contains(expected), "{detail}");
    }
    assert!(StoreError::Internal.bug_detail().is_none());
    assert!(StoreError::WorkConflict.bug_detail().is_none());
}
