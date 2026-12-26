//! Store bootstrap.
use super::*;

impl Store {
    pub(super) fn initialize(path: &Path, mut db: Connection) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let initialized: bool = tx.query_row(
            "SELECT to_regclass('factory_schema') IS NOT NULL", [], |row| row.get(0))?;
        if !initialized {
            tx.execute_batch(include_str!("../../postgres/001_initial.sql"))?;
        }
        let mut version: u32 = tx.query_row("SELECT version FROM factory_schema", [], |row| row.get(0))?;
        if (77..=105).contains(&version) {
            structured_storage::prepare_legacy_archive(&tx)
                .map_err(|error|anyhow::anyhow!("Legacy archive preparation failed: {error:?}"))?;
        }
        // Older upgrade steps already use the current typed ticket/replay code.
        if (71..95).contains(&version) {
            tx.execute_batch(include_str!("../../postgres/095_intent_runner_ticket.sql"))?;
        }
        if (78..95).contains(&version) {
            tx.execute_batch(include_str!("../../postgres/095_intent_runner_history.sql"))?;
        }
        if (78..111).contains(&version) {
            // Legacy replay reads already use the current typed TaskEdit mapping.
            tx.execute_batch(include_str!("../../postgres/112_intent_grill_me_history.sql"))?;
        }
        if version<=85 {
            // Prepare inside the same atomic upgrade before legacy relational
            // round-trips. Historic SQL files remain independent of schema86.
            tx.execute_batch(include_str!("../../postgres/086_intent_state_time.sql"))?;
        }
        if version == 60 {
            tx.execute_batch(include_str!("../../postgres/061_read_indexes.sql"))?;
            version = 61;
        }
        if version == 61 {
            tx.execute_batch(include_str!("../../postgres/062_scheduler_indexes.sql"))?;
            version = 62;
        }
        if version == 62 {
            tx.execute_batch(include_str!("../../postgres/063_snapshot_metadata.sql"))?;
            version = 63;
        }
        if version == 63 {
            tx.execute_batch(include_str!("../../postgres/064_snapshot_reads.sql"))?;
            version = 64;
        }
        if version == 64 {
            tx.execute_batch(include_str!("../../postgres/065_idle_memory_index.sql"))?;
            version = 65;
        }
        if version == 65 {
            tx.execute_batch(include_str!("../../postgres/066_input_purges.sql"))?;
            version = 66;
        }
        if version == 66 {
            tx.execute_batch(include_str!("../../postgres/067_intent_titles.sql"))?;
            version = 67;
        }
        if version == 67 {
            tx.execute_batch(include_str!("../../postgres/068_intent_archive.sql"))?;
            version = 68;
        }
        if version == 68 {
            tx.execute_batch(include_str!("../../postgres/069_archive_unicode.sql"))?;
            version = 69;
        }
        if version == 69 {
            tx.execute_batch(include_str!("../../postgres/070_hot_path_metadata.sql"))?;
            version = 70;
        }
        if version == 70 {
            tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE; DROP VIEW IF EXISTS archived_intents;")?;
            tx.execute_batch(include_str!("../../postgres/071_relational_state.sql"))?;
            tx.execute_batch(include_str!("../../postgres/071_relational_purges.sql"))?;
            tx.execute_batch(include_str!("../../postgres/071_relational_bindings.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/071_ticket_archive.sql"))?;
            tx.execute_batch(include_str!("../../postgres/071_desktop_lists.sql"))?;
            version = 71;
        }
        if version == 71 {
            tx.execute_batch(include_str!("../../postgres/072_request_latency.sql"))?;
            version = 72;
        }
        if version == 72 {
            let old_text: bool = tx.query_row("SELECT data_type='text' FROM information_schema.columns
                WHERE table_schema=current_schema() AND table_name='archive_messages' AND column_name='provider_id'",
                [],|r|r.get(0))?;
            if old_text {
                tx.execute_batch(include_str!("../../postgres/073_archive_model_text.sql"))?;
            }
            tx.execute_batch("UPDATE factory_schema SET version=73")?;
            version = 73;
        }
        if version == 73 {
            tx.execute_batch(include_str!("../../postgres/074_project_harness.sql"))?;
            tx.execute_batch(include_str!("../../postgres/074_command_harness.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/079_runner_identities.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=79")?;
            version=79;
        }
        if version == 79 {
            tx.execute_batch(include_str!("../../postgres/080_project_integrations.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=80")?;
            version=80;
        }
        if version == 80 {
            tx.execute_batch(include_str!("../../postgres/081_sync_targets.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=81")?;
            version=81;
        }
        if version == 81 {
            // Refresh the existing archive membership rule, not a parallel
            // projection. Central integration receipts supersede old run output.
            tx.execute_batch(include_str!("../../postgres/071_ticket_archive.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=82")?;
            version=82;
        }
        if version == 82 {
            tx.execute_batch(include_str!("../../postgres/083_factory_merger.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=83")?;
            version=83;
        }
        if version == 83 {
            tx.execute_batch(include_str!("../../postgres/084_target_main_delivery.sql"))?;
            tx.execute_batch(include_str!("../../postgres/071_ticket_archive.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=84")?;
            version=84;
        }
        if version == 84 {
            tx.execute_batch(include_str!("../../postgres/085_merger_timeline.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=85")?;
            version=85;
        }
        if version == 85 {
            intent_state::migrate(&tx).map_err(|error|anyhow::anyhow!("Canonical intent migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=86")?;
            version=86;
        }
        if version == 86 {
            tx.execute_batch(include_str!("../../postgres/087_inbox.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=87")?;
            version=87;
        }
        if version == 87 {
            tx.execute_batch(include_str!("../../postgres/088_intent_project_knowledge.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=88")?;
            version=88;
        }
        if version == 88 {
            tx.execute_batch(include_str!("../../postgres/089_subagent_archive.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=89")?;
            version=89;
        }
        if version == 89 {
            tx.execute_batch(include_str!("../../postgres/090_direct_cleanup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=90")?;
            version=90;
        }
        if version == 90 {
            tx.execute_batch(include_str!("../../postgres/091_factory_authoritative_integration.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/096_intent_title_input.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=96")?;
            version=96;
        }
        if version == 96 {
            intent_state::install_contract(&tx)
                .map_err(|error|anyhow::anyhow!("Intent acceptance state migration failed: {error:?}"))?;
            tx.execute_batch(include_str!("../../postgres/097_intent_acceptance.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/100_project_engineer.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=100")?;
            version=100;
        }
        if version == 100 {
            tx.execute_batch(include_str!("../../postgres/101_claude_runner.sql"))?;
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
            if !present {tx.execute_batch(include_str!("../../postgres/105_archive_tool_payload.sql"))?;}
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
            tx.execute_batch(include_str!("../../postgres/107_project_handoffs.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=107")?;
            version=107;
        }
        if version == 107 {
            tx.execute_batch(include_str!("../../postgres/108_remove_inbox.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=108")?;
            version=108;
        }
        if version == 108 {
            tx.execute_batch(include_str!("../../postgres/109_session_options.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=109")?;
            version=109;
        }
        if version == 109 {
            tx.execute_batch(include_str!("../../postgres/110_integrator_maintenance.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=110")?;
            version=110;
        }
        if version == 110 {
            tx.execute_batch(include_str!("../../postgres/111_project_agent_cleanup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=111")?;
            version=111;
        }
        if version == 111 {
            tx.execute_batch(include_str!("../../postgres/112_intent_grill_me_history.sql"))?;
            tx.execute_batch(include_str!("../../postgres/112_intent_grill_me.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/114_open_directs.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/117_command_snapshot_bundles.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=117")?;
            version=117;
        }
        if version == 117 {
            tx.execute_batch(include_str!("../../postgres/118_integration_candidate_identity.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=118")?;
            version=118;
        }
        if version == 118 {
            tx.execute_batch(include_str!("../../postgres/119_question_answer_images.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=119")?;
            version=119;
        }
        if version == 119 {
            tx.execute_batch(include_str!("../../postgres/120_direct_prompt_queue.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=120")?;
            version=120;
        }
        if version == 120 {
            tx.execute_batch(include_str!("../../postgres/121_merger_git_output.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=121")?;
            version=121;
        }
        if version == 121 {
            tx.execute_batch(include_str!("../../postgres/122_project_knowledge_tool.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=122")?;
            version=122;
        }
        if version == 122 {
            tx.execute_batch(include_str!("../../postgres/123_settings_values.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/125_intent_inferred_mcps.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/127_engineer_timeline_cleanup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=127")?;
            version=127;
        }
        if version == 127 {
            tx.execute_batch(include_str!("../../postgres/128_queued_prompt_continuation.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=128")?;
            version=128;
        }
        if version == 128 {
            tx.execute_batch(include_str!("../../postgres/129_retire_project_runner_mapping.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=129")?;
            version=129;
        }
        if version == 129 {
            tx.execute_batch(include_str!("../../postgres/130_factory_engineer.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=130")?;
            version=130;
        }
        if version == 130 {
            let installed:bool=tx.query_row(
                "SELECT to_regclass('history_direct_follow_up_run') IS NOT NULL",[],|row|row.get(0))?;
            if !installed {
                tx.execute_batch(include_str!("../../postgres/131_direct_follow_up_history.sql"))?;
            }
            tx.execute_batch("UPDATE factory_schema SET version=131")?;
            version=131;
        }
        if version < 132 {
            tx.execute_batch(include_str!("../../postgres/132_session_interrupts.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=132")?;
            version=132;
        }
        if version == 132 {
            tx.execute_batch(include_str!("../../postgres/133_prompt_delivery.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=133")?;
            version=133;
        }
        if version<134 {
            tx.execute_batch(include_str!("../../postgres/134_integrator_git_batches.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=134")?;
            version=134;
        }
        if version == 134 {
            tx.execute_batch(include_str!("../../postgres/135_intent_blockers.sql"))?;
            intent_state::install_contract(&tx)
                .map_err(|error|anyhow::anyhow!("Intent blocker contract migration failed: {error:?}"))?;
            tx.execute_batch("UPDATE factory_schema SET version=135")?;
            version=135;
        }
        if version == 135 {
            tx.execute_batch(include_str!("../../postgres/136_queued_prompt_receipt_cells.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=136")?;
            version=136;
        }
        if version == 136 {
            tx.execute_batch(include_str!("../../postgres/137_direct_decision_history.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=137")?;
            version=137;
        }
        if version == 137 {
            tx.execute_batch(include_str!("../../postgres/138_factory_merger_blockers.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=138")?;
            version=138;
        }
        if version == 138 {
            // Either branch may already have installed its own version 138.
            tx.execute_batch(include_str!("../../postgres/139_reconcile_release_and_merger.sql"))?;
            tx.execute_batch(include_str!("../../postgres/138_factory_merger_blockers.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=139")?;
            version=139;
        }
        if version == 139 {
            tx.execute_batch(include_str!("../../postgres/140_integrator_timeline_cleanup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=140")?;
            version=140;
        }
        if version == 140 {
            tx.execute_batch(include_str!("../../postgres/141_direct_queue_retries.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=141")?;
            version=141;
        }
        if version == 141 {
            tx.execute_batch(include_str!("../../postgres/142_causal_agent_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=142")?;
            version=142;
        }
        if version == 142 {
            tx.execute_batch(include_str!("../../postgres/143_integration_merger_ownership.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=143")?;
            version=143;
        }
        if version == 143 {
            tx.execute_batch(include_str!("../../postgres/144_direct_queue_wait_history.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=144")?;
            version=144;
        }
        if version == 144 {
            tx.execute_batch(include_str!("../../postgres/145_history_attachment_blobs.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/147_session_interrupt_turn.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=147")?;
            version=147;
        }
        if version == 147 {
            tx.execute_batch(include_str!("../../postgres/148_prompt_cancellation.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=148")?;
            version=148;
        }
        if version == 148 {
            tx.execute_batch(include_str!("../../postgres/149_release_returns.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=149")?;
            version=149;
        }
        if version == 149 {
            tx.execute_batch(include_str!("../../postgres/150_release_tag_returns.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=150")?;
            version=150;
        }
        if version == 150 {
            tx.execute_batch(include_str!("../../postgres/151_remove_runner_restart_holds.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=151")?;
            version=151;
        }
        if version == 151 {
            tx.execute_batch(include_str!("../../postgres/152_automatic_integration_recovery.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=152")?;
            version=152;
        }
        if version == 152 {
            tx.execute_batch(include_str!("../../postgres/153_statistics.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=153")?;
            version=153;
        }
        if version == 153 {
            tx.execute_batch(include_str!("../../postgres/154_token_projection_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=154")?;
            version=154;
        }
        if version == 154 {
            tx.execute_batch(include_str!("../../postgres/155_integration_preview_index.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=155")?;
            version=155;
        }
        if version == 155 {
            tx.execute_batch(include_str!("../../postgres/156_release_duration.sql"))?;
            tx.execute_batch(include_str!("../../postgres/156_release_duration_history.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=156")?;
            version=156;
        }
        if version == 156 {
            tx.execute_batch(include_str!("../../postgres/157_factory_merger_internal_failure.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=157")?;
            version=157;
        }
        if version == 157 {
            tx.execute_batch(include_str!("../../postgres/158_local_checkout_quiet_period.sql"))?;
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
            tx.execute_batch(include_str!("../../postgres/160_archive_root_sequence.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=160")?;
            version=160;
        }
        if version == 160 {
            tx.normalized_history.set(true);
            retired_engineer::retire(&tx)
                .map_err(|error|anyhow::anyhow!("Could not retire Project Engineer: {error:?}"))?;
            tx.execute_batch(include_str!("../../postgres/161_retire_engineer.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=161")?;
            version=161;
        }
        if version == 161 {
            tx.execute_batch(include_str!("../../postgres/162_conversation_order.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=162")?;
            version=162;
        }
        if version == 162 {
            tx.execute_batch(include_str!("../../postgres/163_retire_order_repairs.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=163")?;
            version=163;
        }
        if version == 163 {
            tx.execute_batch(include_str!("../../postgres/164_runner_intent_policy.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=164")?;
            version=164;
        }
        if version == 164 {
            tx.execute_batch(include_str!("../../postgres/165_google_usage.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=165")?;
            version=165;
        }
        if version == 165 {
            tx.execute_batch(include_str!("../../postgres/166_runner_checkout_sync.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=166")?;
            version=166;
        }
        if version == 166 {
            tx.execute_batch(include_str!("../../postgres/167_intent_inputs.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=167")?;
            version=167;
        }
        if version == 167 {
            tx.execute_batch(include_str!("../../postgres/168_statistics_activity_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=168")?;
            version=168;
        }
        if version == 168 {
            // Both branches shipped version 168 with different migrations.
            // Replay both idempotently so either upgrade path converges.
            tx.execute_batch(include_str!("../../postgres/168_chat_admin.sql"))?;
            tx.execute_batch(include_str!("../../postgres/168_statistics_activity_lookup.sql"))?;
            tx.execute_batch(include_str!("../../postgres/169_token_assignment_event_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=169")?;
            version=169;
        }
        if version == 169 {
            // Version 169 also shipped with different migrations on each branch.
            // Converge already-upgraded databases, not just fresh installations.
            tx.execute_batch(include_str!("../../postgres/168_chat_admin.sql"))?;
            tx.execute_batch(include_str!("../../postgres/168_statistics_activity_lookup.sql"))?;
            tx.execute_batch(include_str!("../../postgres/169_token_assignment_event_lookup.sql"))?;
            tx.execute_batch(include_str!("../../postgres/170_purge_history_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=170")?;
            version=170;
        }
        if version == 170 {
            // Either branch may already have installed its own version 170.
            // Replay all idempotent migrations to converge both upgrade paths.
            tx.execute_batch(include_str!("../../postgres/168_chat_admin.sql"))?;
            tx.execute_batch(include_str!("../../postgres/168_statistics_activity_lookup.sql"))?;
            tx.execute_batch(include_str!("../../postgres/169_token_assignment_event_lookup.sql"))?;
            tx.execute_batch(include_str!("../../postgres/170_purge_history_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=171")?;
            version=171;
        }
        if version == 171 {
            // Version 168 also shipped statistics measurements on another branch.
            // Install them idempotently after preserving all existing migrations.
            tx.execute_batch(include_str!("../../postgres/168_statistics_measurements.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=172")?;
            version=172;
        }
        if version == 172 {
            tx.execute_batch(include_str!("../../postgres/173_scoped_scheduler_purge_lookup.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=173")?;
            version=173;
        }
        if version == 173 {
            tx.execute_batch(include_str!("../../postgres/174_direct_decision_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=174")?;
            version=174;
        }
        if version == 174 {
            tx.execute_batch(include_str!("../../postgres/175_background_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=175")?;
            version=175;
        }
        if version == 175 {
            tx.execute_batch(include_str!("../../postgres/176_event_notifications.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=176")?;
            version=176;
        }
        if version==176 {
            tx.execute_batch(include_str!("../../postgres/177_maintenance_notifications.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=177")?;
            version=177;
        }
        if version==177 {
            tx.execute_batch(include_str!("../../postgres/178_capacity_work.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=178")?;
            version=178;
        }
        if version==178 {
            tx.execute_batch(include_str!("../../postgres/179_release_tag_error.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=179")?;
            version=179;
        }
        if version==179 {
            tx.execute_batch(include_str!("../../postgres/180_purge_input_events.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=180")?;
            version=180;
        }
        if version==180 {
            tx.execute_batch(include_str!("../../postgres/181_purge_retry_policy.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=181")?;
            version=181;
        }
        if version==181 {
            tx.execute_batch(include_str!("../../postgres/182_input_purge_notifications.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=182")?;
            version=182;
        }
        if version == 182 {
            tx.execute_batch(include_str!("../../postgres/183_runner_observations.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=183")?;
            version=183;
        }
        if version==183 {
            tx.execute_batch(include_str!("../../postgres/184_scoped_notifications.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=184")?;
            version=184;
        }
        if version==184 {
            tx.execute_batch(include_str!("../../postgres/185_sync_observation_scope.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=185")?;
            version=185;
        }
        if version==185 {
            tx.execute_batch(include_str!("../../postgres/186_work_input_scope.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=186")?;
            version=186;
        }
        if version==186 {
            structured_storage::migrate_event_replay_contracts(&tx)?;
            tx.execute_batch("UPDATE factory_schema SET version=187")?;
            version=187;
        }
        if version==187 {
            tx.execute_batch(include_str!("../../postgres/188_session_navigation.sql"))?;
            tx.execute_batch("UPDATE factory_schema SET version=188")?;
            version=188;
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
}
