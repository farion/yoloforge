"""Source contracts for newer Factory features across the Kotlin migration."""
from pathlib import Path
import unittest

PACKAGE = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


def source(name):
    return (PACKAGE / f"{name}.kt").read_text(encoding="utf-8")


class FactoryMergeContracts(unittest.TestCase):
    def test_integration_overview_preview_follows_the_kotlin_migration(self):
        runs = source("IntentFlowRuns")
        overview_run = runs.split("internal fun IntentFlow.projectOverviewActivityRun", 1)[1].split(
            "internal fun IntentFlow.projectCurrentRun", 1)[0]
        self.assertIn('if (permits(ticket, "accept")) return null', overview_run)
        self.assertIn('child(child(snapshot, "intent_integration_activity"), field(ticket, "id"))', overview_run)
        self.assertIn('if (activity != null) return find("commands", field(activity, "command"))', overview_run)
        self.assertIn('.filter { it.isNotBlank() }.takeLast(3)', overview_run)
        overview = source("ActivityOverview")
        self.assertIn("flow.overviewGitCommands(ticket)", overview)
        self.assertIn("activityRun != null || gitCommands.isNotEmpty()", overview)
        self.assertIn("if (activityRun != null) loadOverviewText(flow, activityRun, target)", overview)
        self.assertIn("target.show(gitCommands.map", overview)
        self.assertFalse((PACKAGE.parents[3] / "java/dev/yoloforge/mobile/MainActivity.java").exists())

    def test_complete_overview_uses_one_response_without_page_merging(self):
        self.assertFalse((PACKAGE / "ApiViewPages.kt").exists())
        self.assertIn('this.request("POST", VIEW_PATH, request)', source("Api"))
        self.assertIn("reader.read(query)", source("Api"))
        self.assertFalse((PACKAGE.parents[3] / "java/dev/yoloforge/mobile/Api.java").exists())

    def test_agent_merge_remains_a_working_merger_phase_after_kotlin_migration(self):
        state = source("IntentState")
        self.assertIn('IntegrationAgentMerge("integration_agent_merge"', state)
        runs = source("IntentFlowRuns")
        branch = next(line for line in runs.splitlines() if "IntentState.IntegrationRetry," in line)
        self.assertIn("IntentState.IntegrationAgentMerge,", branch)
        self.assertIn("if (online) PhaseStatus.WORKING else PhaseStatus.IDLE", branch)
        self.assertFalse((PACKAGE.parents[3] / "java/dev/yoloforge/mobile/IntentFlow.java").exists())

    def test_statistics_remain_compose_and_cancellable_without_snapshot_refresh(self):
        dialog = source("StatisticsDialog")
        self.assertIn("OutputDialogWindow", dialog)
        self.assertIn("runInterruptible(Dispatchers.IO)", dialog)
        self.assertIn("reads.cancel()", dialog)
        self.assertIn("StatisticsData.find(", dialog)
        for legacy in ("Executor", "android.widget.", "new Thread"):
            self.assertNotIn(legacy, dialog)
        events = source("SnapshotEvents")
        self.assertIn('if (decoder.kind == "statistics.updated") statisticsChanged.accept(decoder.aggregateId)', events)
        self.assertIn("else changed.run()", events)
        self.assertIn('statisticsMenu(menu, "intent",', source("ActivityIntentDetails"))
        self.assertNotIn("statisticsButton(header", source("ActivityIntentDetails"))
        self.assertIn('statisticsMenu(menu, "intent", scope)', source("ActivitySessions"))
        self.assertIn("statisticsButton(header", source("ActivitySessions"))

    def test_tokens_use_exact_intent_and_session_totals_in_pills(self):
        self.assertIn("BigInteger", source("TokenTotals"))
        self.assertIn("reader.read(query)", source("Api"))
        overview = source("ActivityOverview")
        self.assertIn("TokenTotals.intentTooltip(", overview)
        self.assertIn('tokens = if (overview || IntentFlow.permits(ticket, "accept")) "" else TokenTotals.intent(', overview)
        self.assertIn("acceptanceStats = TokenTotals.acceptanceStats(snapshot, ticket)", overview)
        self.assertIn("append(stats.tokens)", source("WorkCardView"))
        self.assertNotIn('"by_execution"', overview)
        sessions = source("ActivitySessionLists")
        self.assertIn('TokenTotals.label(snapshot, "by_session", root)', sessions)
        self.assertIn("tokens = tokens", sessions)
        self.assertIn("ComposeStatusPill(card.tokens", source("WorkCardView"))

    def test_scoped_integrator_reuses_task_renderer_and_native_archive_order(self):
        transcript = source("ActivityConversationTranscript")
        self.assertIn("intentMerger!!.renderIntent(", transcript)
        self.assertNotIn("ProjectAutomation.chronological(", transcript)
        self.assertNotIn("ProjectAutomation.intentTimeline(", transcript)
        history = source("ActivityConversationHistory")
        self.assertNotIn('"integrator"', history)
        merger = source("ActivityMergerTimeline")
        self.assertIn("ProjectAutomation.ownedMessages(view, page.messages())", merger)
        self.assertIn("tasks.tasks.keys.retainAll(owned)", merger)
        self.assertIn("val jobs = task.agentMessages()", merger)
        self.assertIn("if (intentScoped) lastView!! else view", merger)

    def test_intent_integrator_is_flat_and_uses_the_standard_native_transcript(self):
        merger = source("ActivityMergerTimeline")
        scoped = merger.split("private fun showIntentTimeline", 1)[1].split("private fun invalidateTaskGit", 1)[0]
        self.assertIn("ProjectAutomation.flatSteps(all)", scoped)
        self.assertIn("factoryRows.before(message, renderer)", scoped)
        self.assertIn("OpenCodeTranscript(timeline", scoped)
        self.assertNotIn("taskGroup", scoped)
        self.assertNotIn("taskGit(integration, 0)", scoped)
        content = source("AutomationContent")
        self.assertIn("R.drawable.ic_factory", content)
        self.assertIn("deterministic: Boolean = false", content)

    def test_follow_up_is_consumed_only_after_delivery_and_engineer_is_retired(self):
        transcript = source("ActivityConversationTranscript")
        self.assertIn("openDirectFollowUp(direct!!, offer.key, offer.brief)", transcript)
        self.assertIn("DirectAction.created(direct, offer.key)", transcript)
        self.assertIn('compose(null, null, direct, "none/without-changes", brief, message)', source("ActivitySubagents"))
        self.assertIn("composeDirectAction = proposal", source("ActivityComposer"))
        self.assertIn('.put("message_id", composeDirectAction)', source("ActivityComposer"))
        self.assertIn("mode.next, actionKey", source("ActivityComposer"))
        self.assertIn("DirectAction.confirmedFollowUp(pending)", source("ActivityDeliveryTransport"))
        self.assertIn('path.endsWith("/engineer/reset")', source("ActivityDeliveryTransport"))
        agents = source("ActivityAgents")
        self.assertNotIn('"/reset"', agents)
        self.assertNotIn("openProjectEngineer", agents)
        self.assertNotIn('NavigationAgent("Engineer"', source("ActivityDrawer"))
        self.assertNotIn('"engineer"', source("ActivityDrawerData"))
        self.assertIn('createDirect(project)', source("ActivityOutput"))
        self.assertIn('OverviewValidationNotice(message, action) { createDirect() }', source("ActivityOverview"))
        self.assertIn('"Sessions auswählen"', agents)
        self.assertNotIn("matchingRunners", source("ProjectRelease") + source("ActivityReleases") + source("ActivitySubagents"))

    def test_scoped_validation_uses_a_timeline_row_instead_of_a_filled_button(self):
        rows = source("ActivityAutomationRows")
        validation = rows.split('"validations" -> {', 1)[1].split('"history" -> {', 1)[0]
        self.assertIn('ProjectAutomation.color(row.optString("state"))', validation)
        self.assertIn("{ openValidation(row) }", validation)
        content = source("AutomationContent").split("internal fun FactoryTimelineActionScreen", 1)[1]
        deterministic = content.split("if (deterministic) {", 1)[1].split("return", 1)[0]
        self.assertIn("FactoryStyle.PANEL", deterministic)
        self.assertIn(".clickable(onClick = action)", deterministic)
        self.assertIn("R.drawable.ic_factory", deterministic)
        self.assertIn("FontFamily.Monospace", deterministic)
        self.assertIn("ComposeStatusPill(it, statusColor)", deterministic)
        self.assertNotIn("ConversationActionScreen", deterministic)


if __name__ == "__main__":
    unittest.main()
