"""Prevent a Java implementation from returning behind Kotlin feature facades."""
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1] / "app/src/main"
PACKAGE = Path("dev/yoloforge/mobile")


class FeatureKotlinMigration(unittest.TestCase):
    def test_activity_tools_status_and_attachment_implementations_are_kotlin(self):
        for name in (
            "MainActivity", "ToolCardProjection", "ToolCardScreen", "ToolOutputDialog",
            "TranscriptToolHeading", "OpenCodeRowActivity", "PhaseSelectorView",
            "ComponentLog", "ComponentLogView", "ConnectionHeaderView",
            "InfrastructureView", "ProviderUsageView", "SessionEditor", "FormEditor",
            "ComposerAttachments", "DocumentAttachments", "PromptFiles",
            "ArchiveBlobs", "ArchiveContent",
            "InfoTooltip", "ProjectEngineer", "ProjectRelease", "ProviderUsage", "ConnectionHeader",
            "ProjectSync", "SectionBackground",
            "FactoryStyle", "Infrastructure", "IntentFlow", "IntentState",
            "ProjectAutomation", "OverviewLane", "OverviewMotion",
        ):
            with self.subTest(name=name):
                self.assertFalse((ROOT / "java" / PACKAGE / f"{name}.java").exists())
                source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
                self.assertNotIn("Legacy" + name, source)
                self.assertGreater(len(source.splitlines()), 15)

    def test_android_production_sources_are_java_free(self):
        self.assertEqual([], list(ROOT.rglob("*.java")))

    def test_all_android_source_sets_including_tests_are_java_free(self):
        self.assertEqual([], list(ROOT.parent.rglob("*.java")))

    def test_migrated_content_does_not_embed_native_widgets(self):
        for name, screen in (
            ("ConnectionHeaderView", "ConnectionHeaderScreen"),
            ("ProviderUsageView", "ProviderUsageScreen"),
            ("ComponentLogView", "ComponentLogScreen"),
            ("InfrastructureView", "InfrastructureScreen"),
            ("HeaderProjectIdentityView", "HeaderProjectIdentityScreen"),
            ("InfoTooltipContent", "InfoTooltipScreen"),
            ("OnboardingScreen", "LoginScreen"),
            ("ProjectChooserScreen", "ProjectChooserScreen"),
            ("WorkCardView", "WorkCardScreen"),
            ("NavigationContent", "NavigationRowScreen"),
            ("SyncContent", "SyncTileScreen"),
            ("ReleaseFormScreen", "ReleaseFormScreen"),
            ("OverviewLaneHeading", "OverviewLaneHeading"),
            ("HeaderTitleView", "HeaderTitleScreen"),
            ("ProjectConfigurationScreen", "ProjectEditorScreen"),
            ("ProjectValuesScreen", "ProjectValuesScreen"),
            ("PhaseSelectorScreen", "PhaseSelectorScreen"),
            ("IntentDetailContent", "IntentPromptScreen"),
            ("AutomationContent", "AutomationBlockScreen"),
            ("RunnerWorkContent", "RunnerWorkScreen"),
            ("PushSettingsContent", "PushSettingsInput"),
            ("ConversationActionsContent", "ConversationActionScreen"),
            ("TranscriptDetailsContent", "TranscriptDetailToggle"),
        ):
            with self.subTest(name=name):
                source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
                self.assertIn(f"fun {screen}(", source)
                for forbidden in ("android.widget.", "AndroidView(", "new TextView", "new ListView"):
                    self.assertNotIn(forbidden, source)

    def test_project_state_has_no_activity_widgets_or_render_triggered_io(self):
        for name in ("ProjectConfigurationViewModel", "ProjectValuesViewModel", "IntentDetailsViewModel"):
            source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
            for forbidden in ("import android.app.", "import android.view.", "import android.widget.", "MainActivity"):
                self.assertNotIn(forbidden, source)
        controller = (ROOT / "kotlin" / PACKAGE / "ActivityProjectEditing.kt").read_text(encoding="utf-8")
        for forbidden in ("EditText", "ImageView", "FactoryStyle.label(", "FactoryStyle.button(", "worker.execute"):
            self.assertNotIn(forbidden, controller)
        activity = (ROOT / "kotlin" / PACKAGE / "MainActivity.kt").read_text(encoding="utf-8")
        for obsolete in ("saveProjectDraft", "projectCreateDraft", "projectCreateServer", "projectDrafts"):
            self.assertNotIn(obsolete, activity)

    def test_header_factories_and_phase_status_are_not_native_widget_facades(self):
        header = (ROOT / "kotlin" / PACKAGE / "ActivityHeader.kt").read_text(encoding="utf-8")
        self.assertIn("NavigationActionView", header)
        self.assertNotIn("ImageButton", header)
        phase = (ROOT / "kotlin" / PACKAGE / "PhaseSelectorView.kt").read_text(encoding="utf-8")
        self.assertIn("AbstractComposeView", phase)
        for forbidden in ("TextView", "LinearLayout", "setCompoundDrawables", "setOnClickListener"):
            self.assertNotIn(forbidden, phase)
        activity = (ROOT / "kotlin" / PACKAGE / "ActivityConversation.kt").read_text(encoding="utf-8")
        self.assertIn("titleStatus: PhaseStatusState?", activity)
        self.assertFalse((ROOT / "kotlin" / PACKAGE / "ActivityIntentHistory.kt").exists())
        detail = (ROOT / "kotlin" / PACKAGE / "ActivityIntentDetails.kt").read_text(encoding="utf-8").split(
            "internal fun MainActivity.intentDetailActions", 1)[0]
        for forbidden in ("worker.execute", "FactoryStyle.label(", "FactoryStyle.statusPill(", "setText(", "loadIntentHistory("):
            self.assertNotIn(forbidden, detail)

    def test_onboarding_activity_only_mounts_compose_and_runs_explicit_actions(self):
        source = (ROOT / "kotlin" / PACKAGE / "ActivityOnboarding.kt").read_text(encoding="utf-8")
        for forbidden in ("EditText", "TextView", "ImageView", "onboardingTile", "factoryArtwork"):
            self.assertNotIn(forbidden, source)
        self.assertIn("LoginScreen(form", source)
        self.assertNotIn("OnboardingScreen", source)
        form = (ROOT / "kotlin" / PACKAGE / "LoginFormState.kt").read_text(encoding="utf-8")
        self.assertNotIn("rememberSaveable(", form)
        self.assertNotIn("data class LoginRequest", form)

    def test_mobile_entry_points_open_remote_login_without_mode_selection(self):
        sources = ROOT / "kotlin" / PACKAGE
        activity = (sources / "MainActivity.kt").read_text(encoding="utf-8")
        self.assertIn('if (vault.get("credentials") == null) login()', activity)
        settings = (sources / "ActivitySettings.kt").read_text(encoding="utf-8")
        disconnect = settings.split("internal fun MainActivity.disconnect(", 1)[1].split(
            "internal fun MainActivity.appSettings(", 1)[0]
        self.assertIn("login(endpoint)", disconnect)
        controller = (sources / "ActivityOnboarding.kt").read_text(encoding="utf-8")
        self.assertIn('screen("Mit Remote-Factory verbinden")', controller)
        self.assertIn("LoginFormState(previousEndpoint.orEmpty())", controller)
        for path in sources.glob("*.kt"):
            with self.subTest(path=path.name):
                source = path.read_text(encoding="utf-8")
                for obsolete in ("fun OnboardingScreen(", "OnboardingTile(", "onboarding(",
                                 "Lokale Factory starten", "Wie möchtest du deine Factory nutzen?"):
                    self.assertNotIn(obsolete, source)

    def test_completed_page_paths_do_not_build_native_content_or_legacy_cards(self):
        for name in ("ActivityDrawer", "ActivityDrawerData", "ActivitySync", "ActivityOverview",
                     "ActivityProjectActions", "ActivityReleases", "OverviewLane",
                     "ActivityConversation", "ActivityConversationControls", "ActivityConversationHistory",
                     "ActivityConversationProjection", "ActivityDirectOptions", "ActivityDelivery",
                     "ActivityInfrastructure", "ActivityFactorySessions", "ActivityMergerTimeline",
                     "ActivitySessionLists", "ActivityAgents", "ActivityProjectSelection", "ActivityPaging",
                     "ActivityWidgets"):
            with self.subTest(name=name):
                source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
                for forbidden in ("FactoryStyle.label(", "FactoryStyle.button(", "FactoryStyle.pill(",
                                  "TextView(", "EditText(", "ImageView(", "newIntentCard(",
                                  "addIntentCardHeader(", "addIntentListPreview(", "AndroidView("):
                    self.assertNotIn(forbidden, source)

    def test_navigation_and_read_only_output_dialogs_no_longer_own_executors(self):
        for name in ("NavigationLoad", "FilePreviewDialog", "ReleaseOutputDialog", "ValidationOutputDialog"):
            source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
            self.assertIn("runInterruptible", source)
            for forbidden in ("ExecutorService", "FutureTask", "Future<", "worker.submit", "Handler("):
                self.assertNotIn(forbidden, source)
        activity = (ROOT / "kotlin" / PACKAGE / "MainActivity.kt").read_text(encoding="utf-8")
        self.assertNotIn("navigationWorker", activity)

    def test_activity_mutations_previews_and_exports_have_no_executor_backdoor(self):
        for path in (ROOT / "kotlin" / PACKAGE).glob("*.kt"):
            source = path.read_text(encoding="utf-8")
            with self.subTest(path=path.name):
                for forbidden in ("ExecutorService", "Executors.", "previewWorker", "worker.execute", "worker.submit"):
                    self.assertNotIn(forbidden, source)
        delivery = (ROOT / "kotlin" / PACKAGE / "ActivityDeliveryTransport.kt").read_text(encoding="utf-8")
        self.assertIn("durableWork(MainActivity.Work", delivery)
        documents = (ROOT / "kotlin" / PACKAGE / "ActivityDocuments.kt").read_text(encoding="utf-8")
        self.assertIn("exports.save(", documents)
        self.assertNotIn("openOutputStream", documents.split("private fun saveLogExport", 1)[0])
        values = (ROOT / "kotlin" / PACKAGE / "ProjectValueDialogs.kt").read_text(encoding="utf-8")
        self.assertIn("mutation.send(body)", values)
        self.assertNotIn("handler.post", values)
        preview = (ROOT / "kotlin" / PACKAGE / "ImagePreviewRepository.kt").read_text(encoding="utf-8")
        self.assertIn("if (!delivered) file?.delete()", preview)
        self.assertIn("inJustDecodeBounds = true", preview)
        self.assertIn("references.decrementAndGet() == 0", preview)
        self.assertNotIn("decodePreviewBitmap(", preview)
        workspace = (ROOT / "kotlin" / PACKAGE / "WorkspaceImagePreview.kt").read_text(encoding="utf-8")
        self.assertIn("downloadWorkspaceFile(", workspace)
        self.assertNotIn('getString("data")', workspace)


if __name__ == "__main__":
    unittest.main()
