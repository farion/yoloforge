#[path = "../runner_command.rs"]
mod runner_command;
include!("tests/stateless_direct_attention_history_uses_the_revision_contract.rs");
include!("tests/stateless_runner_connection_has_a_closed_boolean_contract.rs");
include!("tests/stateless_chat_admin_history.rs");
include!("tests/stateless_archive_stream_revision.rs");
include!("tests/stateless_interrupt_session.rs");
include!("tests/historical_storage.rs");
include!("tests/stateless_task_model_selection_receipt.rs");
