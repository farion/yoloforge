"""Android source-set, Compose host and I/O ownership boundaries."""

import re
import unittest
from pathlib import Path
from check_kotlin_size import ROOT as ANDROID, source_roots
from mobile_sources import kotlin_files

ROOT = ANDROID / "app/src/main"
PACKAGE = Path("dev/yoloforge/mobile")


class FeatureKotlinMigration(unittest.TestCase):
    def test_drawer_uses_navigation_data_without_agent_status_reads(self):
        for name in ("ActivityDrawer", "ActivityDrawerData"):
            source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
            self.assertNotIn("/agents", source)
            self.assertNotIn("AgentNavigationView", source)

    def test_agent_management_does_not_expose_the_retired_engineer_reset_route(self):
        source = (ROOT / "kotlin" / PACKAGE / "ActivityAgents.kt").read_text(encoding="utf-8")
        self.assertNotIn("/reset", source)
        self.assertNotIn("openProjectEngineer", source)

    def test_embedded_composer_does_not_claim_activity_keyboard_insets(self):
        for path in kotlin_files():
            if "Composer" in path.stem:
                self.assertNotIn("imePadding", path.read_text(encoding="utf-8"), str(path))

    def test_unified_history_and_integrator_share_the_native_transcript_renderer(self):
        for name in (
            "ActivityMergerTimeline",
            "ActivityConversationTranscript",
            "IntentHistoryController",
        ):
            source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
            self.assertIn("OpenCodeTranscript", source)
            self.assertNotRegex(
                source, r"ProjectAutomation\s*\.\s*(chronological|intentTimeline)\b"
            )

    def test_all_android_source_sets_including_tests_are_java_free(self):
        self.assertTrue((ROOT / "kotlin" / PACKAGE / "MainActivity.kt").is_file())
        self.assertEqual(
            [], [path for folder in source_roots(ANDROID) for path in folder.rglob("*.java")]
        )

    def test_common_business_logic_and_ui_are_platform_independent(self):
        shared = ANDROID / "shared/src/commonMain/kotlin"
        for name in (
            "IntentState",
            "IntentHistoryPolicy",
            "YoloTheme",
            "ConnectionDetailsScreen",
            "ConnectionStrip",
            "ComponentLogProjection",
            "ComponentLogScreen",
            "DeliveryFeedback",
            "DirectActivity",
            "StatusColors",
            "InfoTooltip",
            "InfoTooltipScreen",
            "InfrastructureCards",
            "InfrastructureScreen",
            "InfrastructureTopology",
            "RunnerActivity",
            "RunnerWork",
            "RunnerWorkContent",
            "ProjectChooserScreen",
            "ProjectLogoScreen",
            "ProjectFactoryMenu",
            "ProjectValuesScreen",
            "ProjectValueDialogs",
            "ProjectValueEditor",
            "ProjectValuesLoader",
            "NavigationContent",
            "ReleaseCardScreen",
            "RunOutputScreen",
            "StatisticsData",
            "StatisticsScreen",
            "SyncContent",
            "SyncStatus",
        ):
            self.assertTrue((shared / PACKAGE / f"{name}.kt").is_file(), name)
            self.assertFalse((ROOT / "kotlin" / PACKAGE / f"{name}.kt").exists(), name)
        for path in shared.rglob("*.kt"):
            with self.subTest(file=path):
                source = path.read_text(encoding="utf-8")
                self.assertNotRegex(
                    source, r"(?m)^\s*import\s+(?:android|java|javax|platform|kotlinx\.cinterop)\."
                )
                self.assertNotRegex(source, r"(?m)^\s*import\s+org\.json\.")
                self.assertNotRegex(source, r"\b(?:MainActivity|AndroidView|LocalContext)\b")

    def test_ui_tests_pin_espresso_with_public_input_manager_access(self):
        gradle = (ANDROID / "app/build.gradle").read_text(encoding="utf-8")
        self.assertIn(
            "androidTestImplementation 'androidx.test.espresso:espresso-core:3.7.0'", gradle
        )

    def test_migrated_content_does_not_embed_native_widgets(self):
        sources = {path: path.read_text(encoding="utf-8") for path in kotlin_files()}
        declarations = {}
        for path, text in sources.items():
            for function in re.findall(r"\bfun\s+(?:<[^>]+>\s+)?(\w+)\s*\(", text):
                declarations.setdefault(function, set()).add(path)
        for name, screen in (
            ("ConnectionHeaderView", "ConnectionHeaderScreen"),
            ("ProviderUsageView", "ProviderUsageScreen"),
            ("ComponentLogView", "ComponentLogScreen"),
            ("InfrastructureView", "InfrastructureScreen"),
            ("HeaderProjectIdentityView", "HeaderProjectIdentityScreen"),
            ("InfoTooltipContent", "InfoTooltipScreen"),
            ("OnboardingScreen", "LoginScreen"),
            ("ProjectChooserScreen", "ProjectChooserScreen"),
            ("ProjectFactoryMenu", "ProjectFactoryMenuScreen"),
            ("ProjectLogoScreen", "ProjectLogoScreen"),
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
            ("ConnectionDetailsScreen", "ConnectionDetailsScreen"),
        ):
            with self.subTest(screen=screen):
                # Leaf composables can move to commonMain independently of the Android host.
                implementations = declarations.get(screen)
                self.assertTrue(implementations, screen)
                for path in implementations | {p for p in sources if p.stem == name}:
                    self.assertNotRegex(
                        sources[path], r"android\.widget\.|\bAndroidView\s*[(\{]", str(path)
                    )

    def test_project_state_has_no_activity_widgets_or_render_triggered_io(self):
        for name in (
            "ProjectConfigurationViewModel",
            "ProjectValuesViewModel",
            "IntentDetailsViewModel",
        ):
            source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
            for forbidden in (
                "import android.app.",
                "import android.view.",
                "import android.widget.",
                "MainActivity",
            ):
                self.assertNotIn(forbidden, source)
        controller = (ROOT / "kotlin" / PACKAGE / "ActivityProjectEditing.kt").read_text(
            encoding="utf-8"
        )
        for forbidden in (
            "EditText",
            "ImageView",
            "FactoryStyle.label(",
            "FactoryStyle.button(",
            "worker.execute",
        ):
            self.assertNotIn(forbidden, controller)

    def test_header_factories_and_phase_status_are_not_native_widget_facades(self):
        header = (ROOT / "kotlin" / PACKAGE / "ActivityHeader.kt").read_text(encoding="utf-8")
        self.assertIn("NavigationActionView", header)
        self.assertNotIn("ImageButton", header)
        phase = (ROOT / "kotlin" / PACKAGE / "PhaseSelectorView.kt").read_text(encoding="utf-8")
        self.assertIn("AbstractComposeView", phase)
        for forbidden in ("TextView", "LinearLayout", "setCompoundDrawables", "setOnClickListener"):
            self.assertNotIn(forbidden, phase)
        detail = (ROOT / "kotlin" / PACKAGE / "ActivityIntentDetails.kt").read_text(
            encoding="utf-8"
        )
        for forbidden in (
            "worker.execute",
            "FactoryStyle.label(",
            "FactoryStyle.statusPill(",
            "setText(",
            "loadIntentHistory(",
        ):
            self.assertNotIn(forbidden, detail)

    def test_onboarding_activity_only_mounts_compose_and_runs_explicit_actions(self):
        source = (ROOT / "kotlin" / PACKAGE / "ActivityOnboarding.kt").read_text(encoding="utf-8")
        for forbidden in ("EditText", "TextView", "ImageView", "onboardingTile", "factoryArtwork"):
            self.assertNotIn(forbidden, source)
        shared = ANDROID / "shared/src/commonMain/kotlin" / PACKAGE
        form = (shared / "LoginFormState.kt").read_text(encoding="utf-8")
        screen = (shared / "OnboardingScreen.kt").read_text(encoding="utf-8")
        self.assertNotIn("rememberSaveable(", screen)
        self.assertNotIn("rememberSaveable(", form)
        self.assertNotIn("data class LoginRequest", form)

    def test_completed_page_paths_do_not_build_native_content_or_legacy_cards(self):
        for name in (
            "ActivityDrawer",
            "ActivityDrawerData",
            "ActivitySync",
            "ActivityOverview",
            "ActivityProjectActions",
            "ActivityReleases",
            "OverviewLane",
            "ActivityConversation",
            "ActivityConversationControls",
            "ActivityConversationHistory",
            "ActivityConversationProjection",
            "ActivityDirectOptions",
            "ActivityDelivery",
            "ActivityInfrastructure",
            "ActivityFactorySessions",
            "ActivityMergerTimeline",
            "ActivitySessionLists",
            "ActivityAgents",
            "ActivityProjectSelection",
            "ActivityPaging",
            "ActivityWidgets",
        ):
            with self.subTest(name=name):
                source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
                for forbidden in (
                    "FactoryStyle.label(",
                    "FactoryStyle.button(",
                    "FactoryStyle.pill(",
                    "TextView(",
                    "EditText(",
                    "ImageView(",
                    "newIntentCard(",
                    "addIntentCardHeader(",
                    "addIntentListPreview(",
                    "AndroidView(",
                ):
                    self.assertNotIn(forbidden, source)

    def test_navigation_and_read_only_output_dialogs_no_longer_own_executors(self):
        for name in (
            "NavigationLoad",
            "FilePreviewDialog",
            "ReleaseOutputDialog",
            "ValidationOutputDialog",
            "StatisticsDialog",
        ):
            source = (ROOT / "kotlin" / PACKAGE / f"{name}.kt").read_text(encoding="utf-8")
            self.assertIn("runInterruptible", source)
            for forbidden in (
                "ExecutorService",
                "FutureTask",
                "Future<",
                "worker.submit",
                "Handler(",
            ):
                self.assertNotIn(forbidden, source)
        activity = (ROOT / "kotlin" / PACKAGE / "MainActivity.kt").read_text(encoding="utf-8")
        self.assertNotIn("navigationWorker", activity)

    def test_activity_mutations_previews_and_exports_have_no_executor_backdoor(self):
        for path in kotlin_files():
            source = path.read_text(encoding="utf-8")
            with self.subTest(path=path.name):
                for forbidden in (
                    "ExecutorService",
                    "Executors.",
                    "previewWorker",
                    "worker.execute",
                    "worker.submit",
                ):
                    self.assertNotIn(forbidden, source)
        delivery = (ROOT / "kotlin" / PACKAGE / "ActivityDeliveryTransport.kt").read_text(
            encoding="utf-8"
        )
        self.assertIn("durableWork(", delivery)
        documents = (ROOT / "kotlin" / PACKAGE / "ActivityDocuments.kt").read_text(encoding="utf-8")
        # Activity may supply an output stream factory, but only the repository owns the write.
        self.assertNotIn(
            "openOutputStream", re.sub(r"DocumentExportRepository\s*\{[^{}]*\}", "", documents)
        )
        values = (ROOT / "kotlin" / PACKAGE / "ProjectValueDialogHost.kt").read_text(
            encoding="utf-8"
        )
        self.assertNotIn("handler.post", values)
        workspace = (ROOT / "kotlin" / PACKAGE / "WorkspaceImagePreview.kt").read_text(
            encoding="utf-8"
        )
        self.assertNotIn('getString("data")', workspace)


if __name__ == "__main__":
    unittest.main()
