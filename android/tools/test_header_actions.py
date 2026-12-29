"""All Android header helpers must share overflow placement and role icons."""
from pathlib import Path
import re
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


class HeaderActionsTest(unittest.TestCase):
    def test_worker_directory_is_a_disabled_header_action_without_a_local_checkout(self):
        source = (SOURCES / "ActivitySessions.kt").read_text(encoding="utf-8")
        header = source.split("internal fun MainActivity.bindSessionMenu(", 1)[1].split(
            "val scope =", 1
        )[0]
        self.assertIn("R.drawable.ic_folder_simple", header)
        self.assertIn("getString(R.string.worker_directory_open), null).blocked", header)
        self.assertIn("getString(R.string.worker_directory_unavailable)", header)
        self.assertNotIn("startActivity", header)

    def test_chat_list_header_uses_chat_icon_while_intents_keep_plus(self):
        source = (SOURCES / "ActivityHeader.kt").read_text(encoding="utf-8")
        self.assertIn(
            'if (policy.createChat) button(R.drawable.ic_chat_circle_text, "Neuer Chat", actions::createChat)',
            source,
        )
        self.assertIn(
            'if (policy.createIntent) button(R.drawable.ic_plus, "Neuer Intent", actions::createIntent)',
            source,
        )

    def test_chat_statistics_and_overflow_follow_lifecycle_actions(self):
        source = (SOURCES / "ActivityReleases.kt").read_text(encoding="utf-8")
        header = source.split("val live: ActivityConversation = ActivityConversation(", 1)[1]
        self.assertLess(header.index('R.drawable.ic_trash'), header.index("bindSessionMenu(header, live)"))
        self.assertLess(header.index('R.drawable.ic_book'), header.index("bindSessionMenu(header, live)"))
        menu = (SOURCES / "ActivitySessions.kt").read_text(encoding="utf-8").split(
            "internal fun MainActivity.bindSessionMenu(", 1)[1]
        self.assertLess(menu.index("statisticsButton(header"), menu.index("R.drawable.ic_dots_three"))

    def test_agent_chat_header_uses_robot_while_release_creation_keeps_plus(self):
        source = (SOURCES / "ActivityOutput.kt").read_text(encoding="utf-8")
        helper = source.split("internal fun MainActivity.newChatHeader(", 1)[1]
        self.assertIn('navigationIcon(header, R.drawable.ic_robot, "Neuer Chat"', helper)
        self.assertNotIn("R.drawable.ic_plus", helper)
        self.assertIn("createDirect(project)", helper)
        for screen in ("ActivityReleases.kt", "ActivityOverview.kt"):
            self.assertIn("newChatHeader(header)", (SOURCES / screen).read_text(encoding="utf-8"))
        releases = (SOURCES / "ActivityReleases.kt").read_text(encoding="utf-8")
        self.assertIn('navigationIcon(header, R.drawable.ic_plus, "Neues Release"', releases)

    def test_phase_selector_separates_compact_surface_from_touch_target(self):
        source = (SOURCES / "PhaseSelectorScreen.kt").read_text(encoding="utf-8")
        self.assertIn(".padding(horizontal = 12.dp, vertical = 4.dp)", source)
        self.assertIn("heightIn(min = 48.dp)", source)
        target, surface = source.split('Row(Modifier.fillMaxWidth().testTag("phase-selector-surface")')
        self.assertIn(".clickable(role = Role.Button, onClick = open)", target)
        self.assertNotIn("background(Color(FactoryStyle.CELL)", target)
        self.assertIn(".background(Color(FactoryStyle.CELL)", surface)
        self.assertNotIn("heightIn", surface)
        self.assertNotIn("TextButton", source)

    def test_navigation_icons_use_the_same_placement_as_icon_buttons(self):
        source = (SOURCES / "ActivityWidgets.kt").read_text(encoding="utf-8")
        helper = source.split("internal fun MainActivity.navigationIcon(", 1)[1].split(
            "internal fun MainActivity.text(", 1
        )[0]
        self.assertIn("iconButton(parent, icon, label, null)", helper)
        self.assertNotIn("addView(", helper)
        self.assertIn("it.blocked = blocked", helper)
        self.assertIn("it.action = action", helper)

    def test_shared_icon_button_marks_overflow_for_order_independent_placement(self):
        source = (SOURCES / "ActivityScreens.kt").read_text(encoding="utf-8")
        self.assertIn("addAction(target, button, resource == R.drawable.ic_dots_three)", source)

    def test_overview_integrator_uses_the_shared_integrator_icon(self):
        source = (SOURCES / "ActivityOverview.kt").read_text(encoding="utf-8")
        self.assertRegex(source, re.compile(
            r'navigationIcon\(header,\s*R\.drawable\.ic_plugs_connected,\s*"Integrator öffnen"'
        ))

    def test_log_actions_are_in_header_overflow_not_above_the_console(self):
        source = (SOURCES / "ActivityInfrastructure.kt").read_text(encoding="utf-8")
        show = source.split("internal fun MainActivity.showLog()", 1)[1].split(
            "internal fun MainActivity.chooseLogExport()", 1
        )[0]
        self.assertIn('iconButton(header, R.drawable.ic_dots_three, "Log-Aktionen", null)', show)
        menu = show.split("OverflowMenu.bind(", 1)[1].split("logView =", 1)[0]
        self.assertIn('menu.action("Aktualisieren"', menu)
        self.assertIn('menu.action("Ältere Einträge laden"', menu)
        self.assertIn('menu.action(getString(R.string.component_log_export)', menu)
        self.assertIn("logLoading", menu)
        self.assertIn("!online", menu)
        console = (SOURCES / "ComponentLogView.kt").read_text(encoding="utf-8")
        self.assertNotIn('Text("Ältere Einträge laden")', console)
        self.assertNotIn("Text(stringResource(R.string.component_log_export))", console)


    def test_ready_handoff_is_a_link_below_the_composer_not_a_transcript_control(self):
        source = (SOURCES / "ActivityConversationProjection.kt").read_text(encoding="utf-8")
        self.assertIn("handoffLink?.visibility = View.GONE", source)
        link = source.split("if (controls!!.showHandoffLink(sessionWriteBlocker()))", 1)[1]
        self.assertIn("ConversationActionView(owner, link = true)", link)
        self.assertIn("surface!!.addView(handoffLink", link)
        self.assertIn('handoffLink!!.show("An Factory übergeben"', link)
        self.assertIn("setManual(root, false)", link)
        self.assertNotIn("addControl(extra, handoffLink", source)
        delivery = (SOURCES / "ActivityDeliveryTransport.kt").read_text(encoding="utf-8")
        self.assertIn("liveConversation?.handoffLink?.visibility = View.GONE", delivery)

    def test_handoff_is_in_session_menu_with_the_same_blockers_and_endpoint(self):
        source = (SOURCES / "ActivitySessions.kt").read_text(encoding="utf-8")
        menu = source.split("if (live.controls?.handoff == true)", 1)[1].split(
            "if (live.ticket != null)", 1)[0]
        self.assertIn('menu.action("An Factory übergeben"', menu)
        self.assertIn("sessionWriteBlocker() ?: live.controls!!.handoffBlocked", menu)
        self.assertIn("setManual(IntentFlow.root(live.run), false)", menu)


if __name__ == "__main__":
    unittest.main()
