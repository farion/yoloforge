//! PostgreSQL writes, request deduplication and event creation share one transaction.
use factory_core::*;
use factory_protocol::*;
use crate::database::{self as pg, params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{de::DeserializeOwned, Serialize};
pub(crate) mod releases;
pub(crate) mod project_checks;
use sha2::{Digest, Sha256};
mod termination_storage;
mod checkpoint_storage;
mod intent_knowledge;
mod desktop_observations;
mod controller_lifecycle;
mod agent_policy;
pub(crate) mod settings_values;
use std::{
    path::Path,
    sync::Arc,
};

#[derive(Debug, Clone)]
pub enum StoreError {
    Forbidden(&'static str),
    Invalid(&'static str),
    ValueInput(String),
    NotFound,
    RequestConflict,
    RevisionConflict(Revision),
    Internal,
    UsageEvaluation(String),
    WorkConflict,
    WorkState(&'static str),
    WorkBusy(&'static str),
    WorkOwnership(&'static str),
    SessionPurging,
    ReadProjectionPending,
}
type Result<T> = std::result::Result<T, StoreError>;
pub const SCHEMA_VERSION: u32 = 177;
#[doc(hidden)]
pub mod migration_fixture;
pub mod migration_check;
impl From<pg::Error> for StoreError {
    fn from(_error: pg::Error) -> Self {
        eprintln!("Store database operation failed: {_error:?}");
        Self::Internal
    }
}
impl From<serde_json::Error> for StoreError {
    fn from(_: serde_json::Error) -> Self {
        Self::Internal
    }
}

#[derive(Clone)]
pub struct Store(pub(crate) Arc<pg::Pool>, Arc<tokio::sync::Notify>, Arc<std::path::PathBuf>, Option<Arc<settings_values::Vault>>,
    Arc<std::sync::Mutex<read_observations::Observations>>,
    Arc<std::sync::RwLock<usage_totals::Cache>>);

#[derive(Default)]
pub struct DurableSnapshot {
    pub runner_names: std::collections::BTreeMap<RunnerId, String>,
    pub intent_archive: Option<std::collections::BTreeMap<ProjectId, IntentArchiveSummary>>,
    pub intent_archive_context: Vec<Ticket>,
    pub project_sync: std::collections::BTreeMap<ProjectId, factory_protocol::project_sync::State>,
    pub release_failures: Vec<factory_protocol::releases::FailureNotice>,
    pub intent_routing_commands: std::collections::BTreeMap<TicketId, CommandId>,
    pub intent_integration_activity: std::collections::BTreeMap<TicketId, factory_protocol::desktop_reads::IntegrationPreview>,
    pub manual_sessions: Vec<CommandId>,
    pub prompt_deliveries: Vec<PromptDeliveryState>,
    pub deferred_manual_turns: Vec<RunnerCommand>,
    pub draft_resets: Vec<DraftReset>,
    pub intent_problems: Vec<IntentProblem>,
    pub directs: Vec<factory_protocol::directs::Direct>,
    pub token_totals: ObservedTokenTotals,
    pub session_activity_unix_ms: std::collections::BTreeMap<String, u64>,
    pub command_failed_unix_ms: std::collections::BTreeMap<CommandId, u64>,
    pub editable_tasks: std::collections::BTreeMap<TicketId, Revision>,
    pub session_titles: std::collections::BTreeMap<String, String>,
    pub intent_session_activity: std::collections::BTreeMap<TicketId, String>,
    pub session_closures: Vec<SessionClosure>,
    pub compactions: Vec<Compaction>,
    pub runtime_terminations: Vec<RuntimeTermination>,
    pub token_budgets: Vec<TokenBudget>,
    pub scheduler_policies: Vec<SchedulerPolicy>,
    pub projects: Vec<Project>,
    pub tickets: Vec<Ticket>,
    pub cursor: u64,
    pub streams: Vec<Workstream>,
    pub commands: Vec<RunnerCommand>,
    pub questions: Vec<Question>,
    pub controls: Vec<StreamControl>,
}

impl Store {
    pub fn scheduler_wakeup(&self) -> Arc<tokio::sync::Notify> {
        self.1.clone()
    }

    fn wake_scheduler(&self) {
        self.1.notify_one();
    }

    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::open_with_git_root(path, None)
    }

    pub fn open_with_git_root(path: &Path, root: Option<&Path>) -> anyhow::Result<Self> {
        let mut store = Self::initialize(path, Connection::open(path)?)?;
        if let Some(root) = root {
            anyhow::ensure!(root.is_absolute(), "Factory Git storage path must be absolute");
            let root = root.canonicalize()?;
            std::fs::File::open(&root)?.sync_all()?;
            tempfile::NamedTempFile::new_in(&root)?.as_file().sync_all()?;
            store.verify_git_root(&root)?;
            store.2 = Arc::new(root);
        }
        eprintln!("Factory Git storage (server filesystem): {}", store.2.display());
        Ok(store)
    }

    #[doc(hidden)]
    pub fn open_test(path: &Path) -> anyhow::Result<Self> {
        Self::initialize(path, Connection::open_test(path)?)
    }

    fn initialize(path: &Path, mut db: Connection) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let initialized: bool = tx.query_row(
            "SELECT to_regclass('factory_schema') IS NOT NULL", [], |row| row.get(0))?;
        if !initialized {
            tx.execute_batch(include_str!("../postgres/001_initial.sql"))?;
        }
        let mut version: u32 = tx.query_row("SELECT version FROM factory_schema", [], |row| row.get(0))?;
        if (77..=105).contains(&version) {
            structured_storage::prepare_legacy_archive(&tx)
                .map_err(|error|anyhow::anyhow!("Legacy archive preparation failed: {error:?}"))?;
        }
        // Older upgrade steps already use the current typed ticket/replay code.
        if (71..95).contains(&version) {
            tx.execute_batch(include_str!("../postgres/095_intent_runner_ticket.sql"))?;
        }
        if (78..95).contains(&version) {
            tx.execute_batch(include_str!("../postgres/095_intent_runner_history.sql"))?;
        }
        if (78..111).contains(&version) {
            // Legacy replay reads already use the current typed TaskEdit mapping.
            tx.execute_batch(include_str!("../postgres/112_intent_grill_me_history.sql"))?;
        }
        if version<=85 {
            // Prepare inside the same atomic upgrade before legacy relational
            // round-trips. Historic SQL files remain independent of schema86.
            tx.execute_batch(include_str!("../postgres/086_intent_state_time.sql"))?;
        }
        if version == 60 {
            tx.execute_batch(include_str!("../postgres/061_read_indexes.sql"))?;
            version = 61;
        }
        if version == 61 {
            tx.execute_batch(include_str!("../postgres/062_scheduler_indexes.sql"))?;
            version = 62;
        }
        if version == 62 {
            tx.execute_batch(include_str!("../postgres/063_snapshot_metadata.sql"))?;
            version = 63;
        }
        if version == 63 {
            tx.execute_batch(include_str!("../postgres/064_snapshot_reads.sql"))?;
            version = 64;
        }
        if version == 64 {
            tx.execute_batch(include_str!("../postgres/065_idle_memory_index.sql"))?;
            version = 65;
        }
        if version == 65 {
            tx.execute_batch(include_str!("../postgres/066_input_purges.sql"))?;
            version = 66;
        }
        if version == 66 {
            tx.execute_batch(include_str!("../postgres/067_intent_titles.sql"))?;
            version = 67;
        }
        if version == 67 {
            tx.execute_batch(include_str!("../postgres/068_intent_archive.sql"))?;
            version = 68;
        }
        if version == 68 {
            tx.execute_batch(include_str!("../postgres/069_archive_unicode.sql"))?;
            version = 69;
        }
        if version == 69 {
            tx.execute_batch(include_str!("../postgres/070_hot_path_metadata.sql"))?;
            version = 70;
        }
        if version == 70 {
            tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE; DROP VIEW IF EXISTS archived_intents;")?;
            tx.execute_batch(include_str!("../postgres/071_relational_state.sql"))?;
            tx.execute_batch(include_str!("../postgres/071_relational_purges.sql"))?;
            tx.execute_batch(include_str!("../postgres/071_relational_bindings.sql"))?;
            relational::migrate_projects(&tx)?;
            scheduler_policy::migrate(&tx)?;
            token_budgets::migrate(&tx)?;
            relational::migrate_streams(&tx)?;
            relational::migrate_tickets(&tx)?;
            command_storage::migrate(&tx)?;
            termination_storage::migrate(&tx)?;
            checkpoint_storage::migrate(&tx)?;
            archive_state_storage::migrate(&tx)?;
            catalog_storage::migrate(&tx)?;
            workflow_storage::migrate(&tx)?;
            structured_storage::migrate(&tx)?;
            controls::migrate(&tx)?;
            compaction::migrate(&tx)?;
            project_sync_storage::migrate(&tx)?;
            review_storage::migrate(&tx)?;
            supervisor_policy::migrate(&tx)?;
            excerpts::migrate(&tx)?;
            tx.execute_batch(include_str!("../postgres/071_ticket_archive.sql"))?;
            tx.execute_batch(include_str!("../postgres/071_desktop_lists.sql"))?;
            version = 71;
        }
        if version == 71 {
            tx.execute_batch(include_str!("../postgres/072_request_latency.sql"))?;
            version = 72;
        }
        if version == 72 {
            let old_text: bool = tx.query_row("SELECT data_type='text' FROM information_schema.columns
                WHERE table_schema=current_schema() AND table_name='archive_messages' AND column_name='provider_id'",
                [],|r|r.get(0))?;
            if old_text {
                tx.execute_batch(include_str!("../postgres/073_archive_model_text.sql"))?;
            }
            tx.execute_batch("UPDATE factory_schema SET version=73")?;
            version = 73;
        }
        if version == 73 {
            tx.execute_batch(include_str!("../postgres/074_project_harness.sql"))?;
            tx.execute_batch(include_str!("../postgres/074_command_harness.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=74")?;
            version=74;
        }
        if version == 74 {
            question_answers::migrate(&tx)?;
            tx.execute_batch("UPDATE factory_schema SET version=75")?;
            version=75;
        }
        if version == 75 {
            question_payloads::migrate(&tx)?;
            tx.execute_batch("UPDATE factory_schema SET version=76")?;
            version=76;
        }
        if version == 76 {
            structured_storage::migrate_native_archive(&tx)?;
            tx.execute_batch("UPDATE factory_schema SET version=77")?;
            version=77;
        }
        if version == 77 {
            structured_storage::migrate_event_replay(&tx)?;
            tx.execute_batch("UPDATE factory_schema SET version=78")?;
            version=78;
        }
        if version == 78 {
            tx.execute_batch(include_str!("../postgres/079_runner_identities.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=79")?;
            version=79;
        }
        if version == 79 {
            tx.execute_batch(include_str!("../postgres/080_project_integrations.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=80")?;
            version=80;
        }
        if version == 80 {
            tx.execute_batch(include_str!("../postgres/081_sync_targets.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=81")?;
            version=81;
        }
        if version == 81 {
            // Refresh the existing archive membership rule, not a parallel
            // projection. Central integration receipts supersede old run output.
            tx.execute_batch(include_str!("../postgres/071_ticket_archive.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=82")?;
            version=82;
        }
        if version == 82 {
            tx.execute_batch(include_str!("../postgres/083_factory_merger.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=83")?;
            version=83;
        }
        if version == 83 {
            tx.execute_batch(include_str!("../postgres/084_target_main_delivery.sql"))?;
            tx.execute_batch(include_str!("../postgres/071_ticket_archive.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=84")?;
            version=84;
        }
        if version == 84 {
            tx.execute_batch(include_str!("../postgres/085_merger_timeline.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=85")?;
            version=85;
        }
        if version == 85 {
            intent_state::migrate(&tx).map_err(|error|anyhow::anyhow!("Canonical intent migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=86")?;
            version=86;
        }
        if version == 86 {
            tx.execute_batch(include_str!("../postgres/087_inbox.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=87")?;
            version=87;
        }
        if version == 87 {
            tx.execute_batch(include_str!("../postgres/088_intent_project_knowledge.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=88")?;
            version=88;
        }
        if version == 88 {
            tx.execute_batch(include_str!("../postgres/089_subagent_archive.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=89")?;
            version=89;
        }
        if version == 89 {
            tx.execute_batch(include_str!("../postgres/090_direct_cleanup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=90")?;
            version=90;
        }
        if version == 90 {
            tx.execute_batch(include_str!("../postgres/091_factory_authoritative_integration.sql"))?;
            intent_state::install_contract(&tx)
                .map_err(|error|anyhow::anyhow!("Factory integration state contract migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=91")?;
            version=91;
        }
        if version == 91 {
            intent_state::migrate_reviews(&tx)
                .map_err(|error|anyhow::anyhow!("Reviewer state migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=92")?;
            version=92;
        }
        if version == 92 {
            tx.execute_batch("UPDATE factory_schema SET version=93")?;
            version=93;
        }
        if version == 93 {
            intent_state::install_contract(&tx)
                .map_err(|error|anyhow::anyhow!("Concrete execution action migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=94")?;
            version=94;
        }
        if version == 94 {
            tx.execute_batch("ALTER TABLE tickets ADD FOREIGN KEY (requested_runner) REFERENCES runner_identities(id);
                UPDATE factory_schema SET version=95")?;
            version=95;
        }
        if version == 95 {
            tx.execute_batch(include_str!("../postgres/096_intent_title_input.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=96")?;
            version=96;
        }
        if version == 96 {
            intent_state::install_contract(&tx)
                .map_err(|error|anyhow::anyhow!("Intent acceptance state migration failed: {error:?}"))?;
            tx.execute_batch(include_str!("../postgres/097_intent_acceptance.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=97")?;
            version=97;
        }
        if version == 97 {
            tx.execute_batch("UPDATE factory_schema SET version=98")?;
            version=98;
        }
        if version == 98 {
            tx.execute_batch("UPDATE factory_schema SET version=99")?;
            version=99;
        }
        if version == 99 {
            tx.execute_batch(include_str!("../postgres/100_project_engineer.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=100")?;
            version=100;
        }
        if version == 100 {
            tx.execute_batch(include_str!("../postgres/101_claude_runner.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=101")?;
            version=101;
        }
        if version == 101 {
            tx.execute_batch("UPDATE factory_schema SET version=102")?;
            version=102;
        }
        if version == 102 {
            tx.execute_batch("UPDATE factory_schema SET version=103")?;
            version=103;
        }
        if version == 103 {
            tx.execute_batch("UPDATE factory_schema SET version=104")?;
            version=104;
        }
        if version == 104 {
            let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM information_schema.columns
                WHERE table_schema=current_schema() AND table_name='archive_native_content'
                    AND column_name='tool_payload_state')",[],|row|row.get(0))?;
            if !present {tx.execute_batch(include_str!("../postgres/105_archive_tool_payload.sql"))?;}
            tx.execute_batch("UPDATE factory_schema SET version=105")?;
            version=105;
        }
        if version == 105 {
            structured_storage::remove_legacy_archive(&tx)
                .map_err(|error|anyhow::anyhow!("Generic archive migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=106")?;
            version=106;
        }
        if version == 106 {
            tx.execute_batch(include_str!("../postgres/107_project_handoffs.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=107")?;
            version=107;
        }
        if version == 107 {
            tx.execute_batch(include_str!("../postgres/108_remove_inbox.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=108")?;
            version=108;
        }
        if version == 108 {
            tx.execute_batch(include_str!("../postgres/109_session_options.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=109")?;
            version=109;
        }
        if version == 109 {
            tx.execute_batch(include_str!("../postgres/110_integrator_maintenance.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=110")?;
            version=110;
        }
        if version == 110 {
            tx.execute_batch(include_str!("../postgres/111_project_agent_cleanup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=111")?;
            version=111;
        }
        if version == 111 {
            tx.execute_batch(include_str!("../postgres/112_intent_grill_me_history.sql"))?;
            tx.execute_batch(include_str!("../postgres/112_intent_grill_me.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=112")?;
            version=112;
        }
        if version == 112 {
            manual_sessions::migrate_held_statuses(&tx)
                .map_err(|error|anyhow::anyhow!("Manual session status migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=113")?;
            version=113;
        }
        if version == 113 {
            tx.execute_batch(include_str!("../postgres/114_open_directs.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=114")?;
            version=114;
        }
        if version == 114 {
            intent_state::install_contract(&tx)
                .map_err(|error|anyhow::anyhow!("Intent recovery state migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=115")?;
            version=115;
        }
        if version == 115 {
            tx.execute_batch(&intent_state::lifecycle_sql())?;
            tx.execute_batch("UPDATE factory_schema SET version=116")?;
            version=116;
        }
        if version == 116 {
            tx.execute_batch(include_str!("../postgres/117_command_snapshot_bundles.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=117")?;
            version=117;
        }
        if version == 117 {
            tx.execute_batch(include_str!("../postgres/118_integration_candidate_identity.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=118")?;
            version=118;
        }
        if version == 118 {
            tx.execute_batch(include_str!("../postgres/119_question_answer_images.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=119")?;
            version=119;
        }
        if version == 119 {
            tx.execute_batch(include_str!("../postgres/120_direct_prompt_queue.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=120")?;
            version=120;
        }
        if version == 120 {
            tx.execute_batch(include_str!("../postgres/121_merger_git_output.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=121")?;
            version=121;
        }
        if version == 121 {
            tx.execute_batch(include_str!("../postgres/122_project_knowledge_tool.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=122")?;
            version=122;
        }
        if version == 122 {
            tx.execute_batch(include_str!("../postgres/123_settings_values.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=123")?;
            version=123;
        }
        if version == 123 {
            structured_storage::ensure_native_payload(&tx)
                .map_err(|error|anyhow::anyhow!("Native payload migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=124")?;
            version=124;
        }
        if version == 124 {
            tx.execute_batch(include_str!("../postgres/125_intent_inferred_mcps.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=125")?;
            version=125;
        }
        if version == 125 {
            intent_state::migrate_assigned_executions(&tx)
                .map_err(|error|anyhow::anyhow!("Assigned execution state migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=126")?;
            version=126;
        }
        if version == 126 {
            tx.execute_batch(include_str!("../postgres/127_engineer_timeline_cleanup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=127")?;
            version=127;
        }
        if version == 127 {
            tx.execute_batch(include_str!("../postgres/128_queued_prompt_continuation.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=128")?;
            version=128;
        }
        if version == 128 {
            tx.execute_batch(include_str!("../postgres/129_retire_project_runner_mapping.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=129")?;
            version=129;
        }
        if version == 129 {
            tx.execute_batch(include_str!("../postgres/130_factory_engineer.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=130")?;
            version=130;
        }
        if version == 130 {
            tx.execute_batch(include_str!("../postgres/131_direct_follow_up_history.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=131")?;
            version=131;
        }
        if version < 132 {
            tx.execute_batch(include_str!("../postgres/132_session_interrupts.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=132")?;
            version=132;
        }
        if version == 132 {
            tx.execute_batch(include_str!("../postgres/133_prompt_delivery.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=133")?;
            version=133;
        }
        if version<134 {
            tx.execute_batch(include_str!("../postgres/134_integrator_git_batches.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=134")?;
            version=134;
        }
        if version == 134 {
            tx.execute_batch(include_str!("../postgres/135_intent_blockers.sql"))?;
            intent_state::install_contract(&tx)
                .map_err(|error|anyhow::anyhow!("Intent blocker contract migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=135")?;
            version=135;
        }
        if version == 135 {
            tx.execute_batch(include_str!("../postgres/136_queued_prompt_receipt_cells.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=136")?;
            version=136;
        }
        if version == 136 {
            tx.execute_batch(include_str!("../postgres/137_direct_decision_history.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=137")?;
            version=137;
        }
        if version == 137 {
            tx.execute_batch(include_str!("../postgres/138_factory_merger_blockers.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=138")?;
            version=138;
        }
        if version == 138 {
            // Either branch may already have installed its own version 138.
            tx.execute_batch(include_str!("../postgres/139_reconcile_release_and_merger.sql"))?;
            tx.execute_batch(include_str!("../postgres/138_factory_merger_blockers.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=139")?;
            version=139;
        }
        if version == 139 {
            tx.execute_batch(include_str!("../postgres/140_integrator_timeline_cleanup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=140")?;
            version=140;
        }
        if version == 140 {
            tx.execute_batch(include_str!("../postgres/141_direct_queue_retries.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=141")?;
            version=141;
        }
        if version == 141 {
            tx.execute_batch(include_str!("../postgres/142_causal_agent_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=142")?;
            version=142;
        }
        if version == 142 {
            tx.execute_batch(include_str!("../postgres/143_integration_merger_ownership.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=143")?;
            version=143;
        }
        if version == 143 {
            tx.execute_batch(include_str!("../postgres/144_direct_queue_wait_history.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=144")?;
            version=144;
        }
        if version == 144 {
            tx.execute_batch(include_str!("../postgres/145_history_attachment_blobs.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=145")?;
            version=145;
        }
        if version == 145 {
            // Former manual Intent pauses now wait for automatic release, not
            // user input. Refresh the relational attention predicate as well.
            intent_state::install_contract(&tx)
                .map_err(|error|anyhow::anyhow!("Automatic Intent pause release contract migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=146")?;
            version=146;
        }
        if version == 146 {
            tx.execute_batch(include_str!("../postgres/147_session_interrupt_turn.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=147")?;
            version=147;
        }
        if version == 147 {
            tx.execute_batch(include_str!("../postgres/148_prompt_cancellation.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=148")?;
            version=148;
        }
        if version == 148 {
            tx.execute_batch(include_str!("../postgres/149_release_returns.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=149")?;
            version=149;
        }
        if version == 149 {
            tx.execute_batch(include_str!("../postgres/150_release_tag_returns.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=150")?;
            version=150;
        }
        if version == 150 {
            tx.execute_batch(include_str!("../postgres/151_remove_runner_restart_holds.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=151")?;
            version=151;
        }
        if version == 151 {
            tx.execute_batch(include_str!("../postgres/152_automatic_integration_recovery.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=152")?;
            version=152;
        }
        if version == 152 {
            tx.execute_batch(include_str!("../postgres/153_statistics.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=153")?;
            version=153;
        }
        if version == 153 {
            tx.execute_batch(include_str!("../postgres/154_token_projection_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=154")?;
            version=154;
        }
        if version == 154 {
            tx.execute_batch(include_str!("../postgres/155_integration_preview_index.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=155")?;
            version=155;
        }
        if version == 155 {
            tx.execute_batch(include_str!("../postgres/156_release_duration.sql"))?;
            tx.execute_batch(include_str!("../postgres/156_release_duration_history.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=156")?;
            version=156;
        }
        if version == 156 {
            tx.execute_batch(include_str!("../postgres/157_factory_merger_internal_failure.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=157")?;
            version=157;
        }
        if version == 157 {
            tx.execute_batch(include_str!("../postgres/158_local_checkout_quiet_period.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=158")?;
            version=158;
        }
        if version == 158 {
            structured_storage::ensure_metadata_payload(&tx)
                .map_err(|error|anyhow::anyhow!("Native metadata preparation failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=159")?;
            version=159;
        }
        if version == 159 {
            tx.execute_batch(include_str!("../postgres/160_archive_root_sequence.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=160")?;
            version=160;
        }
        if version == 160 {
            tx.normalized_history.set(true);
            retired_engineer::retire(&tx)
                .map_err(|error|anyhow::anyhow!("Could not retire Project Engineer: {error:?}"))?;
            tx.execute_batch(include_str!("../postgres/161_retire_engineer.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=161")?;
            version=161;
        }
        if version == 161 {
            tx.execute_batch(include_str!("../postgres/162_conversation_order.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=162")?;
            version=162;
        }
        if version == 162 {
            tx.execute_batch(include_str!("../postgres/163_retire_order_repairs.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=163")?;
            version=163;
        }
        if version == 163 {
            tx.execute_batch(include_str!("../postgres/164_runner_intent_policy.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=164")?;
            version=164;
        }
        if version == 164 {
            tx.execute_batch(include_str!("../postgres/165_google_usage.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=165")?;
            version=165;
        }
        if version == 165 {
            tx.execute_batch(include_str!("../postgres/166_runner_checkout_sync.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=166")?;
            version=166;
        }
        if version == 166 {
            tx.execute_batch(include_str!("../postgres/167_intent_inputs.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=167")?;
            version=167;
        }
        if version == 167 {
            tx.execute_batch(include_str!("../postgres/168_statistics_activity_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=168")?;
            version=168;
        }
        if version == 168 {
            // Both branches shipped version 168 with different migrations.
            // Replay both idempotently so either upgrade path converges.
            tx.execute_batch(include_str!("../postgres/168_chat_admin.sql"))?;
            tx.execute_batch(include_str!("../postgres/168_statistics_activity_lookup.sql"))?;
            tx.execute_batch(include_str!("../postgres/169_token_assignment_event_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=169")?;
            version=169;
        }
        if version == 169 {
            // Version 169 also shipped with different migrations on each branch.
            // Converge already-upgraded databases, not just fresh installations.
            tx.execute_batch(include_str!("../postgres/168_chat_admin.sql"))?;
            tx.execute_batch(include_str!("../postgres/168_statistics_activity_lookup.sql"))?;
            tx.execute_batch(include_str!("../postgres/169_token_assignment_event_lookup.sql"))?;
            tx.execute_batch(include_str!("../postgres/170_purge_history_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=170")?;
            version=170;
        }
        if version == 170 {
            // Either branch may already have installed its own version 170.
            // Replay all idempotent migrations to converge both upgrade paths.
            tx.execute_batch(include_str!("../postgres/168_chat_admin.sql"))?;
            tx.execute_batch(include_str!("../postgres/168_statistics_activity_lookup.sql"))?;
            tx.execute_batch(include_str!("../postgres/169_token_assignment_event_lookup.sql"))?;
            tx.execute_batch(include_str!("../postgres/170_purge_history_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=171")?;
            version=171;
        }
        if version == 171 {
            // Version 168 also shipped statistics measurements on another branch.
            // Install them idempotently after preserving all existing migrations.
            tx.execute_batch(include_str!("../postgres/168_statistics_measurements.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=172")?;
            version=172;
        }
        if version == 172 {
            tx.execute_batch(include_str!("../postgres/173_scoped_scheduler_purge_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=173")?;
            version=173;
        }
        if version == 173 {
            tx.execute_batch(include_str!("../postgres/174_direct_decision_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=174")?;
            version=174;
        }
        if version == 174 {
            tx.execute_batch(include_str!("../postgres/175_background_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=175")?;
            version=175;
        }
        if version == 175 {
            tx.execute_batch(include_str!("../postgres/176_event_notifications.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=176")?;
            version=176;
        }
        if version==176 {
            tx.execute_batch(include_str!("../postgres/177_maintenance_notifications.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=177")?;
            version=177;
        }
        anyhow::ensure!(version == SCHEMA_VERSION, "unsupported Factory database schema version");
        intent_state::ensure_contract(&tx)
            .map_err(|error|anyhow::anyhow!("Current Intent state contract installation failed: {error:?}"))?;
        tx.normalized_history.set(true);
        // Hard invariant: zero JSON/JSONB columns, zero IS JSON check constraints,
        // and zero legacy document columns anywhere in PostgreSQL.
        let json_columns: u64 = tx.query_row(
            "SELECT COUNT(*) FROM information_schema.columns
             WHERE table_schema=current_schema() AND data_type IN ('json','jsonb')",
            [],
            |row| row.get(0),
        )?;
        anyhow::ensure!(json_columns == 0, "Database schema contains {json_columns} JSON/JSONB column(s); zero JSON is permitted.");
        let is_json_checks: u64 = tx.query_row(
            "SELECT COUNT(*) FROM pg_constraint c JOIN pg_namespace n ON n.oid=c.connamespace
             WHERE n.nspname=current_schema() AND c.contype='c'
               AND pg_get_constraintdef(c.oid) ILIKE '%IS JSON%'",
            [],
            |row| row.get(0),
        )?;
        anyhow::ensure!(is_json_checks == 0, "Database schema contains {is_json_checks} IS JSON check constraint(s); zero JSON is permitted.");
        let legacy_doc_columns: u64 = tx.query_row(
            "SELECT COUNT(*) FROM information_schema.columns
             WHERE table_schema=current_schema()
               AND ((table_name<>'archive_blob_chunks' AND column_name='data')
                    OR column_name IN ('payload','response','pending_turn','archive_metadata','desktop_metadata','snapshot_metadata','input_hashes','scope_ids'))",
            [],
            |row| row.get(0),
        )?;
        anyhow::ensure!(legacy_doc_columns == 0, "Database schema contains {legacy_doc_columns} legacy document column(s); zero JSON is permitted.");
        releases::fail_active(&tx, None)
            .map_err(|error| anyhow::anyhow!("Could not recover interrupted releases: {error:?}"))?;
        let has_secrets = tx.query_row("SELECT EXISTS(SELECT 1 FROM settings_values WHERE ciphertext IS NOT NULL)
            OR EXISTS(SELECT 1 FROM google_usage_settings)", [], |row| row.get::<_, bool>(0))?;
        let mut key_path = path.as_os_str().to_os_string();
        key_path.push(".values-key");
        let vault = settings_values::Vault::open(std::path::Path::new(&key_path), has_secrets)?;
        tx.commit()?;
        let pool = pg::Pool::new(db)?;
        let mut retired_push_path = path.as_os_str().to_os_string();
        retired_push_path.push(".android-push.json");
        match std::fs::remove_file(retired_push_path) {
            Ok(()) => {},
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(anyhow::anyhow!("Could not remove retired Android Inbox push settings: {error}")),
        }
        let mut sync_path = path.as_os_str().to_os_string();
        sync_path.push(".project-sync");
        let store=Self(Arc::new(pool), Arc::new(tokio::sync::Notify::new()), Arc::new(sync_path.into()), Some(Arc::new(vault)),
            Default::default(), Default::default());
        Ok(store)
    }

    fn mutate<T: Serialize + DeserializeOwned>(
        &self,
        id: RequestId,
        operation: &str,
        body: &impl Serialize,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        self.mutate_with_legacy(id, operation, body, None, change)
    }

    /// Receipt-backed admission with a current-state response. Replays validate
    /// the request header but never reconstruct a historical response document.
    fn mutate_current<T:Serialize>(&self,id:RequestId,operation:&str,body:&impl Serialize,
        current:impl FnOnce(&Transaction<'_>,bool)->Result<T>)->Result<T> {
        let fingerprint=mutation::fingerprint(operation,body)?;
        let mut db=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let applied=structured_storage::request_receipt_applied(&tx,id,&fingerprint,None)?;
        let response=current(&tx,applied)?;
        if !applied {
            structured_storage::insert_request_receipt(&tx,id,&fingerprint,
                &serde_json::to_value(&response)?,Some(std::any::type_name::<T>()))?;
        }
        tx.commit()?;
        Ok(response)
    }

    fn mutate_with_legacy<T: Serialize + DeserializeOwned, B: Serialize>(
        &self, id: RequestId, operation: &str, body: &B, legacy: Option<&B>,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        self.mutate_guarded(id,operation,body,legacy, |_| Ok(()),change)
    }

    fn mutate_guarded<T: Serialize + DeserializeOwned, B: Serialize>(
        &self, id: RequestId, operation: &str, body: &B, legacy: Option<&B>,
        authorize: impl FnOnce(&Transaction<'_>) -> Result<()>,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let fingerprint_for = |body: &B| mutation::fingerprint(operation,body);
        let fingerprint = fingerprint_for(body)?;
        let legacy = legacy.map(fingerprint_for).transpose()?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let response=mutation::apply(
            ||authorize(&tx),
            ||structured_storage::load_request_receipt(&tx,id,&fingerprint,legacy.as_deref()),
            ||change(&tx),
            |response|structured_storage::insert_request_receipt(&tx,id,&fingerprint,
                &serde_json::to_value(response)?,Some(std::any::type_name::<T>())),
        )?;
        tx.commit()?;
        Ok(response)
    }

    pub fn create_project(&self, body: CreateProject) -> Result<Project> {
        self.mutate(body.request_id, "project.create", &body, |tx| {
            project_fields(&body.name, &body.repository, &body.base_branch)?;
            if let Some(logo) = &body.logo {
                logo.png_bytes().map_err(StoreError::Invalid)?;
            }
            let project = Project {
                logo: body.logo.clone(),
                runner_mapping: Some(ProjectRunnerMapping::Automatic),
                key: numbering::project_key(tx,&body.name,body.key.as_deref(),None)?,
                deleted: false,
                max_sessions: default_session_limit(),
                paused: false,
                runner_bindings: Default::default(),
                mirrors: Default::default(),
                setup: None,
                id: ProjectId::new(),
                revision: Revision(1),
                name: body.name.clone(),
                repository: body.repository.clone(),
                base_branch: body.base_branch.clone(),
                created_unix_ms: super::unix_ms(),
                profile: ExecutionProfile::default(),
            };
            relational::save_project(tx,&project)?;
            event(tx, "project.created", project.id.to_string(), &project)?;
            numbering::reserve_key(tx,project.id,&project.key)?;
            Ok(project)
        })
    }

    pub fn create_ticket(&self, body: CreateTicket) -> Result<Ticket> {
        self.mutate(body.request_id, "ticket.create", &body, |tx| {
            ticket_fields(
                &body.title,
                &body.description,
                &body.acceptance_criteria,
                body.priority,
            )?;
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
                [body.project_id.to_string()],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(StoreError::NotFound);
            }
            let now = super::unix_ms();
            let mut ticket = Ticket {
                state_changed_unix_ms: now,
                key: numbering::next_reference(tx,body.project_id)?,
                draft: false,
                files: vec![],
                execution_command: None,
                requested_session: None,
                requested_runner: None,
                session_prompt_request: None,
                routing_note: String::new(),
                intent_title: None,
                intent_title_requested_unix_ms: None,
                prompt: None,
                images: vec![],
                depends_on: vec![],
                id: TicketId::new(),
                project_id: body.project_id,
                revision: Revision(1),
                title: body.title.clone(),
                description: body.description.clone(),
                acceptance_criteria: body.acceptance_criteria.clone(),
                priority: body.priority,
                status: TicketState::Backlog,
                created_unix_ms: now,
                updated_unix_ms: now,
            };
            relational::save_ticket(tx,&mut ticket)?;
            event(tx, "ticket.created", ticket.id.to_string(), &ticket)?;
            Ok(ticket)
        })
    }

    pub fn update_project(&self, id: ProjectId, body: UpdateProject) -> Result<Project> {
        self.mutate(
            body.request_id,
            &format!("project.update/{id}"),
            &body,
            |tx| {
                tasks::require_no_publication_recovery(tx, id)?;
                let mut project=relational::load_project(tx,id)?;
                if project.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(project.revision));
                }
                if body.name.is_none() && body.repository.is_none() && body.base_branch.is_none() && body.key.is_none() && body.runner_mapping.is_none() && body.logo.is_none() {
                    return Err(StoreError::Invalid("Project update is empty"));
                }
                if body
                    .repository
                    .as_ref()
                    .is_some_and(|v| v != &project.repository)
                    || body
                        .base_branch
                        .as_ref()
                        .is_some_and(|v| v != &project.base_branch)
                {
                    if releases::locked(tx, id)? { return Err(StoreError::WorkConflict); }
                    let has_streams: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM streams WHERE project_id=$1)",
                        [id.to_string()],
                        |r| r.get(0),
                    )?;
                    if has_streams {
                        return Err(StoreError::WorkConflict);
                    }
                }
                if let Some(v) = &body.name {
                    project.name = v.clone();
                }
                if let Some(change) = &body.logo {
                    if let Some(logo) = &change.image {
                        logo.png_bytes().map_err(StoreError::Invalid)?;
                    }
                    project.logo = change.image.clone();
                }
                if let Some(key) = &body.key {
                    if key.trim().is_empty() {return Err(StoreError::Invalid("Projektkürzel darf nicht leer sein"));}
                    let key=numbering::project_key(tx,&project.name,Some(key),Some(id))?;
                    if key!=project.key {
                        numbering::rename(tx,id,&key)?;
                        project.key=key;
                    }
                }
                if let Some(v) = &body.repository {
                    project.repository = v.clone();
                    if let Some(setup) = &mut project.setup {
                        setup.repository_source = v.clone();
                    }
                }
                if let Some(v) = &body.base_branch {
                    project.base_branch = v.clone();
                }
                if project.repository != "factory:managed" && !project.mirrors.is_empty() {
                    return Err(StoreError::WorkConflict);
                }
                project_fields(&project.name, &project.repository, &project.base_branch)?;
                project.revision.0 = project
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                relational::save_project(tx,&project)?;
                event(tx, "project.updated", id.to_string(), &project)?;
                Ok(project)
            },
        )
    }
    pub fn set_project_mirror(&self, id: ProjectId, body: SetProjectMirror) -> Result<Project> {
        self.set_project_mirror_inner(id, body, None)
    }
    pub(crate) fn set_verified_project_mirror(&self, id: ProjectId, body: SetProjectMirror, base: &str) -> Result<Project> {
        self.set_project_mirror_inner(id, body, Some(base))
    }
    pub(crate) fn mirror_checkout_base(&self, id: ProjectId) -> Result<String> {
        project_sync::confirmed_checkout_base(&*self.0.read().map_err(|_| StoreError::Internal)?, id)
    }
    fn set_project_mirror_inner(&self, id: ProjectId, body: SetProjectMirror, verified_base: Option<&str>) -> Result<Project> {
        self.mutate(body.request_id, &format!("project.mirror/{id}"), &body, |tx| {
            tasks::require_no_publication_recovery(tx, id)?;
            let mut project=relational::load_project(tx,id)?;
            if project.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(project.revision));
            }
            if let Some(base) = verified_base {
                if project_sync::confirmed_checkout_base(tx, id)? != base {
                    return Err(StoreError::Invalid("Der Factory-Stand hat sich geändert. Arbeitskopie erneut prüfen."));
                }
            }
            update_mirror(&mut project, &body)?;
            project.revision.0 += 1;
            relational::save_project(tx,&project)?;
            event(tx, "project.mirror", id.to_string(), &project)?;
            Ok(project)
        })
    }

    pub fn update_ticket(&self, id: TicketId, body: UpdateTicket) -> Result<Ticket> {
        self.mutate(
            body.request_id,
            &format!("ticket.update/{id}"),
            &body,
            |tx| {
                let mut ticket=relational::load_visible_ticket(tx,id)?;
                if let Some(state)=body.status {
                    if state!=ticket.status && state!=TicketState::Cancelled {
                        return Err(StoreError::Invalid("Intent-Zustand nur über eine fachliche Aktion ändern"));
                    }
                    if state==TicketState::Cancelled && !ticket.status.permits("cancel") {
                        return Err(StoreError::WorkConflict);
                    }
                }
                if ticket.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(ticket.revision));
                }
                let cancelling = body.status == Some(TicketState::Cancelled) && ticket.status != TicketState::Cancelled;
                if cancelling {
                    tasks::require_no_publication_recovery(tx, ticket.project_id)?;
                    draft_resets::require_not_resetting(tx, id)?;
                    if ticket.status.completed() {
                        return Err(StoreError::WorkConflict);
                    }
                    ticket.draft = false;
                    ticket.routing_note = "Vom Benutzer abgebrochen".into();
                }
                if body.status.is_some_and(|s|matches!(s.lifecycle(),TicketState::Validating|TicketState::ReworkQueued))
                    || (matches!(ticket.status.lifecycle(), TicketState::Validating | TicketState::ReworkQueued)
                        && body.status != Some(TicketState::Cancelled))
                {
                    return Err(StoreError::Invalid("Ticket validation is managed by the Reviewer"));
                }
                ticket.revision.0 = ticket
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                if body.title.is_none()
                    && body.description.is_none()
                    && body.acceptance_criteria.is_none()
                    && body.priority.is_none()
                    && body.status.is_none()
                {
                    return Err(StoreError::Invalid("Ticket update is empty"));
                }
                if let Some(value) = &body.title {
                    ticket.title = value.clone();
                }
                if let Some(value) = &body.description {
                    ticket.description = value.clone();
                }
                if let Some(value) = &body.acceptance_criteria {
                    ticket.acceptance_criteria = value.clone();
                }
                if let Some(value) = body.priority {
                    ticket.priority = value;
                }
                if let Some(value) = body.status {
                    ticket.status = value;
                }
                ticket_fields(
                    &ticket.title,
                    &ticket.description,
                    &ticket.acceptance_criteria,
                    ticket.priority,
                )?;
                ticket.updated_unix_ms = super::unix_ms();
                let changed=relational::update_ticket_header(tx,&mut ticket,body.expected_revision)?;
                if changed != 1 {
                    return Err(StoreError::Internal);
                }
                // Persist the terminal state before closing native questions:
                // their synchronous observers must not revive this Intent or
                // advance its optimistic revision during cancellation.
                if cancelling {tasks::stop_deleted_intent(tx,&ticket)?;}
                event(tx, "ticket.updated", id.to_string(), &ticket)?;
                Ok(ticket)
            },
        )
    }

    pub fn snapshot(&self) -> Result<DurableSnapshot> {
        self.snapshot_with_usage(false, false)
    }

    pub fn desktop_snapshot(&self) -> Result<DurableSnapshot> {
        self.snapshot_with_usage(true, false)
    }

    pub fn desktop_snapshot_with_intent_archive(&self) -> Result<DurableSnapshot> {
        self.snapshot_with_usage(true, true)
    }

    pub fn runner_snapshot(&self, runner: RunnerId) -> Result<(Vec<Project>, Vec<Workstream>, Vec<RunnerCommand>)> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let projects=relational::query_projects(&tx,"WHERE NOT p.deleted AND (
            EXISTS(SELECT 1 FROM streams s WHERE s.project_id=p.id AND s.runner_id=$1)
            OR EXISTS(SELECT 1 FROM project_runner_bindings r WHERE r.project_id=p.id AND r.runner_id=$1)
            OR EXISTS(SELECT 1 FROM project_setups s WHERE s.project_id=p.id AND s.runner_id=$1))
            ORDER BY p.rowid",[runner.to_string()])?;
        let streams=relational::query_streams(&tx,"WHERE s.runner_id=$1 ORDER BY s.rowid,s.id",[runner.to_string()])?;
        let commands = command_storage::select(
            &tx,
            "SELECT id FROM commands WHERE runner_id=$1 ORDER BY rowid NULLS FIRST",
            [runner.to_string()],
        )?;
        tx.commit()?;
        Ok((projects, streams, commands))
    }

    pub fn runner_presence_candidates(&self, runner: RunnerId) -> Result<Vec<RunnerCommand>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let commands = command_storage::list_select(
            &tx,
            "WITH agents AS (
                SELECT c.id,c.rowid,COALESCE(a.continuation_root,c.id) AS root,
                    MAX(c.rowid) OVER(PARTITION BY COALESCE(a.continuation_root,c.id)) AS latest
                FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
                WHERE c.runner_id=$1 AND c.kind='run_agent'
             ), workspaces AS (
                SELECT c.id,c.rowid,MAX(c.rowid) OVER(PARTITION BY c.stream_id) AS latest
                FROM commands c
                WHERE c.runner_id=$1 AND c.kind='prepare_workspace' AND c.state='succeeded'
             ), candidates AS (
                SELECT id,rowid FROM agents a
                WHERE (rowid=latest OR rowid IS NULL)
                    AND NOT EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=a.root)
                UNION ALL
                SELECT id,rowid FROM workspaces WHERE rowid=latest OR rowid IS NULL
             ) SELECT id FROM candidates ORDER BY rowid NULLS FIRST",
            [runner.to_string()],
        )?;
        tx.commit()?;
        Ok(commands)
    }

    fn snapshot_with_usage(&self, include_usage: bool, paged_intents: bool) -> Result<DurableSnapshot> {
        let mut timing = DbTiming::new(if include_usage { "desktop_snapshot" } else { "snapshot" });
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        timing.acquired();
        let tx = db.read_transaction()?;
        let cursor = tx.query_row("SELECT COALESCE(MAX(sequence),0) FROM events", [], |r| {
            r.get(0)
        })?;
        let projects=relational::query_projects(&tx,"WHERE NOT p.deleted ORDER BY p.rowid",[])?;
        let (tickets, intent_archive_context, intent_archive) = if paged_intents {
            let (tickets, context, summary) = snapshots::paged_intent_tickets(&tx)?;
            (tickets, context, Some(summary))
        } else if include_usage {
            (relational::select_tickets_without_blobs(
                &tx,
                "SELECT t.id FROM tickets t WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id) ORDER BY t.rowid NULLS FIRST",
                [],
            )?, Vec::new(), None)
        } else {
            (relational::select_tickets(
                &tx,
                "SELECT t.id FROM tickets t WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id) ORDER BY t.rowid NULLS FIRST",
                [],
            )?, Vec::new(), None)
        };
        let intent_problems = desktop::intent_problems(&tx)?;
        let draft_resets = workflow_storage::query_draft_resets(
            &tx,
            "SELECT request_id,ticket_id,command_id,root_id,stream_id,ownership_epoch::text AS ownership_epoch,completed<>0 AS is_completed
             FROM draft_resets WHERE completed=0 ORDER BY rowid NULLS FIRST",
            [],
        )?.into_iter().map(|(d, _)| d).collect();
        let mut editable_tasks = std::collections::BTreeMap::new();
        for ticket in &tickets {
            if tasks::editable(&tx, ticket)? {
                editable_tasks.insert(ticket.id, ticket.revision);
            }
        }
        let streams=relational::query_streams(&tx,"ORDER BY s.rowid,s.id",[])?;
        let commands: Vec<RunnerCommand> = if include_usage {
            command_storage::list_select(&tx, "SELECT id FROM commands ORDER BY rowid NULLS FIRST", [])?
        } else {
            command_storage::select(&tx, "SELECT id FROM commands ORDER BY rowid NULLS FIRST", [])?
        };
        let questions = structured_storage::query_questions(
            &tx,
            &format!("SELECT {} FROM questions q ORDER BY q.rowid NULLS FIRST", structured_storage::QUESTION_HEADER_COLS),
            [],
        )?;
        let controls = controls::query(&tx,"ORDER BY rowid NULLS FIRST",[])?;
        let scheduler_policies = scheduler_policy::query(&tx,"ORDER BY p.rowid NULLS FIRST",[])?;
        let token_budgets = token_budgets::query(&tx,"ORDER BY rowid NULLS FIRST",[])?;
        let session_closures = tx.prepare(&format!("SELECT {} FROM session_closures ORDER BY rowid NULLS FIRST",
            sessions::CLOSURE_COLUMNS))?.query_map([], sessions::closure_row)?
            .collect::<pg::Result<Vec<_>>>()?;
        let compactions = compaction::query(&tx,"ORDER BY rowid NULLS FIRST",[])?;
        let runtime_terminations = termination_storage::query(&tx,"ORDER BY t.rowid NULLS FIRST",[])?;
        let session_titles = {
            let mut stmt=tx.prepare("SELECT e.session_id,e.session_title FROM excerpts e JOIN commands c ON c.id=e.command_id WHERE e.session_title IS NOT NULL ORDER BY c.created_ms NULLS FIRST,e.captured_ms NULLS FIRST")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut titles = std::collections::BTreeMap::new();
            for row in rows {
                let (id, title) = row?;
                if !title.trim().is_empty() {
                    titles.insert(id, title);
                }
            }
            titles.extend(directs::session_titles(&tx,None)?);
            titles
        };
        let session_activity_unix_ms = {
            let mut statement=tx.prepare(
                "SELECT c.id,MAX(e.created_unix_ms) FROM commands c JOIN events e ON e.aggregate_id=c.id AND e.kind IN ('command.created','command.updated') GROUP BY c.id
                 UNION ALL
                 SELECT q.command_id,MAX(e.created_unix_ms) FROM questions q JOIN events e ON e.aggregate_id=q.id AND e.kind IN ('question.created','question.updated') GROUP BY q.command_id")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))
            })?;
            let mut by_command = std::collections::BTreeMap::<String, u64>::new();
            for row in rows {
                let (id, time) = row?;
                by_command
                    .entry(id)
                    .and_modify(|value| *value = (*value).max(time))
                    .or_insert(time);
            }
            let mut activity = std::collections::BTreeMap::<String, u64>::new();
            for command in commands.iter().filter(|c| c.kind == CommandKind::RunAgent) {
                let time = by_command
                    .get(&command.id.to_string())
                    .copied()
                    .unwrap_or(command.created_unix_ms)
                    .max(command.created_unix_ms);
                activity
                    .entry(command.session_id())
                    .and_modify(|value| *value = (*value).max(time))
                    .or_insert(time);
            }
            activity
        };
        let command_failed_unix_ms = {
            let mut stmt = tx.prepare(
                "SELECT c.id,MIN(e.created_unix_ms) FROM commands c
                 JOIN events e ON e.aggregate_id=c.id AND e.kind='command.updated'
                  WHERE c.state='failed' AND e.entity_state='failed'
                 GROUP BY c.id",
            )?;
            let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))?;
            let mut failed = std::collections::BTreeMap::new();
            for row in rows {
                let (id, time) = row?;
                failed.insert(id.parse().map_err(|_| StoreError::Internal)?, time);
            }
            failed
        };
        let token_totals = if include_usage {
            self.cached_token_totals()?
        } else {
            ObservedTokenTotals::default()
        };
        let intent_session_activity = if include_usage {
            let current = paged_intents.then(|| tickets.iter().map(|t| t.id).collect::<Vec<_>>());
            excerpts::intent_activity(&tx, current.as_deref())?
        } else {
            Default::default()
        };
        let directs = directs::list(&tx, None)?;
        let intent_routing_commands = {
            let mut stmt = tx.prepare("SELECT r.ticket_id,r.command_id
                FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
                WHERE NOT r.resolved
                AND r.input NOT LIKE 'title-only:%'
                AND t.status IN ('backlog','ready')
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.map(|row| {
                let (ticket, command) = row?;
                Ok((ticket.parse().map_err(|_| StoreError::Internal)?,
                    command.parse().map_err(|_| StoreError::Internal)?))
            }).collect::<Result<_>>()?
        };
        let manual_sessions = manual_sessions::list(&tx)?;
        let prompt_deliveries = session_prompt_queue::delivery_states(&tx, None)?;
        let deferred_manual_turns = manual_sessions::deferred_turns(&tx)?;
        let release_failures = releases::failure_notices(&tx)?;
        let project_sync = project_sync::states(&tx)?;
        let runner_names = runner_identities::names(&tx)?;
        tx.commit()?;
        Ok(DurableSnapshot {
            runner_names,
            intent_archive,
            intent_archive_context,
            project_sync,
            release_failures,
            intent_routing_commands,
            intent_integration_activity: Default::default(),
            manual_sessions,
            prompt_deliveries,
            deferred_manual_turns,
            draft_resets,
            intent_problems,
            directs,
            token_totals,
            session_activity_unix_ms,
            command_failed_unix_ms,
            editable_tasks,
            session_titles,
            intent_session_activity,
            session_closures,
            compactions,
            runtime_terminations,
            token_budgets,
            scheduler_policies,
            projects,
            tickets,
            cursor,
            streams,
            commands,
            questions,
            controls,
        })
    }

    pub fn events(&self, after: u64, limit: u32) -> Result<EventPage> {
        self.read_events(after, limit, false)
    }

    pub(crate) fn health_probe(&self) -> Result<()> {
        let mut timing = DbTiming::new("health");
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        timing.acquired();
        let _: u32 = db.query_row("SELECT version FROM factory_schema", [], |row| row.get(0))?;
        Ok(())
    }

    fn read_events(&self, after: u64, limit: u32, health: bool) -> Result<EventPage> {
        if after > i64::MAX as u64 || !(1..=500).contains(&limit) {
            return Err(StoreError::Invalid("Invalid event cursor or limit"));
        }
        let mut timing = health.then(|| DbTiming::new("health"));
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        if let Some(timing) = &mut timing {
            timing.acquired();
        }
        let events = structured_storage::query_events(
            &db,
            "SELECT sequence,kind,aggregate_id,created_unix_ms FROM events WHERE sequence>$1 ORDER BY sequence NULLS FIRST LIMIT $2",
            params![after, limit],
        )?;
        let next_cursor = events.last().map_or(after, |e| e.sequence);
        Ok(EventPage {
            events,
            next_cursor,
        })
    }
}
struct DbTiming {
    operation: &'static str,
    started: std::time::Instant,
    acquired: Option<std::time::Instant>,
}

impl DbTiming {
    fn new(operation: &'static str) -> Self {
        Self { operation, started: std::time::Instant::now(), acquired: None }
    }
    fn acquired(&mut self) {
        self.acquired = Some(std::time::Instant::now());
    }
}

impl Drop for DbTiming {
    fn drop(&mut self) {
        let finished = std::time::Instant::now();
        if finished.duration_since(self.started).as_millis() >= 500 {
            let acquired = self.acquired.unwrap_or(finished);
            eprintln!("factory_db_timing operation={} pool_wait_ms={} work_ms={}",
                self.operation, acquired.duration_since(self.started).as_millis(),
                finished.duration_since(acquired).as_millis());
        }
    }
}
mod models;
mod google_usage;
pub use models::enable_factory_claude_agent;
mod mcp;
mod remote_mcp;
mod skills;
mod factory_skills;

mod archive;
mod conversation_order;
mod subagent_assets;
mod archive_blobs;
mod archive_state_storage;
mod catalog_storage;
mod structured_storage;
mod workflow_storage;
mod checkpoints;
mod compaction;
mod command_storage;
mod controls;
mod desktop;
mod desktop_reads;
mod read_observations;
pub use desktop_reads::DesktopRead;
mod relational;
mod harness_storage;
mod question_answers;
mod question_payloads;
mod draft_resets;
mod devices;
mod excerpts;
mod knowledge;
mod memory;
mod push;
mod delivery;
mod question_orchestrator;
mod questions;
mod reviews;
mod review_storage;
mod routing;
mod runner_work;
mod runner_identities;
mod scheduler;
mod scheduler_policy;
#[path = "store/project_sync.rs"]
pub(crate) mod project_sync;
mod git_tags;
mod project_integrations;
mod release_returns;
pub mod factory_merger;
pub mod factory_orchestrator;
mod factory_engineer;
mod git_journal;
mod project_merger;
mod sync_targets;
mod sync_worker;
mod project_sync_storage;
mod validation;
mod sessions;
mod directs;
mod session_options;
mod manual_sessions;
mod agent_handoff;
mod session_prompt_queue;
mod intent_inputs;
mod merger;
mod main_delivery;
mod setup;
mod supervisor;
mod supervisor_policy;
mod tasks;
mod intent_actions;
mod intent_state;
mod legacy_completion;
pub use legacy_completion::LegacyCompletionProof;
mod task_history;
mod numbering;
mod termination;
mod input_purges;
mod token_budgets;
mod usage;
mod usage_totals;
mod statistics;
mod statistics_native;
mod snapshots;
pub(crate) mod work;
mod workspace_recovery;

fn append_event(tx: &Connection, kind: &str, id: &str, payload: &impl Serialize) -> Result<u64> {
    structured_storage::insert_event(tx, kind, id, &serde_json::to_value(payload)?)
}
fn event(tx: &Transaction<'_>, kind: &str, id: String, payload: &impl Serialize) -> Result<()> {
    let payload=serde_json::to_value(payload)?;
    structured_storage::insert_event(tx,kind,&id,&payload)?;
    tx.wake_events_on_commit();
    // Workstream/command events already carry their execution owner. Other
    // command inputs (answers, compaction, steering) identify the command.
    // This closes the old timer-only wakeup gap without polling or waking
    // unrelated runners for a session-local input.
    if matches!(kind,"stream.updated"|"stream.control.retry"|"question.updated")
        || kind=="session.compaction" && payload["state"]=="requested" {
        if let Some(runner)=payload["runner_id"].as_str().and_then(|id|id.parse().ok()) {
            tx.wake_runner_on_commit(runner);
        } else if let Some(command)=payload["command_id"].as_str() {
            let runner:Option<String>=tx.query_row("SELECT runner_id FROM commands WHERE id=$1",
                [command],|row|row.get(0)).optional()?;
            if let Some(runner)=runner {
                tx.wake_runner_on_commit(runner.parse().map_err(|_|StoreError::Internal)?);
            }
        }
    }
    if crate::sync_work::project_event(kind) && kind != "project.sync" {
        tx.wake_sync_on_commit();
    }
    if matches!(kind, "project.updated" | "project.session_limit" | "models.factory_changed" | "models.project_changed") {
        tx.wake_all_on_commit();
    }
    Ok(())
}

impl Store {
    pub fn events_changed(&self) -> &tokio::sync::Notify { &self.0.work_wakeups.events }
}
fn project_fields(name: &str, repository: &str, base_branch: &str) -> Result<()> {
    line(name, 120)?;
    line(repository, 2048)?;
    line(base_branch, 200)?;
    // Repository metadata is not a credential store. SSH usernames are allowed.
    if repository.contains("://") {
        let url = url::Url::parse(repository)
            .map_err(|_| StoreError::Invalid("Invalid repository URL"))?;
        if url.password().is_some()
            || (matches!(url.scheme(), "http" | "https") && !url.username().is_empty())
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(StoreError::Invalid(
                "Repository URL must not contain credentials, query or fragment",
            ));
        }
    }
    Ok(())
}
fn update_mirror(project: &mut Project, mirror: &SetProjectMirror) -> Result<()> {
    if project.repository != "factory:managed" {
        return Err(StoreError::Invalid("Local mirrors require a Factory-managed project"));
    }
    if mirror.path.is_empty() {
        project.mirrors.remove(&mirror.runner_id);
        return Ok(());
    }
    if mirror.path.len() > 4096
        || mirror.path.chars().any(char::is_control)
        || !work::absolute_runner_path(&mirror.path)
    {
        return Err(StoreError::Invalid("Mirror path must be absolute on its runner"));
    }
    project.mirrors.insert(mirror.runner_id, ProjectMirror { path: mirror.path.clone() });
    Ok(())
}

fn line(value: &str, max: usize) -> Result<()> {
    if value.trim().is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(StoreError::Invalid(
            "Empty, oversized or invalid single-line field",
        ));
    }
    Ok(())
}
fn ticket_fields(title: &str, description: &str, criteria: &str, priority: u8) -> Result<()> {
    line(title, 240)?;
    if priority > 3
        || [description, criteria].iter().any(|s| {
            s.len() > 32768
                || s.chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        })
    {
        return Err(StoreError::Invalid("Invalid priority or multiline text"));
    }
    Ok(())
}
mod project_agents;
mod chat_tools;
mod chat_admin;
mod mutation;
mod retired_engineer;
