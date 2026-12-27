"""The unified Intent document must use the existing native interaction paths."""
from pathlib import Path
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


class IntentHistoryInteractionsTest(unittest.TestCase):
    def test_section_menu_has_no_date_and_header_has_no_current_step(self):
        labels = (SOURCES / "IntentHistoryLabels.kt").read_text(encoding="utf-8")
        label = labels.split("fun Context.intentHistorySectionLabel(", 1)[1].split("\n}", 1)[0]
        self.assertIn("return intentHistorySectionTitle(command, number)", label)
        self.assertNotIn("created_unix_ms", label)
        header = (SOURCES / "HeaderTitleView.kt").read_text(encoding="utf-8")
        self.assertNotIn("intent_current_step", header)
        viewport = (SOURCES / "ConversationViewport.kt").read_text(encoding="utf-8")
        self.assertIn("Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL", viewport)
        self.assertIn("R.string.conversation_jump_end", viewport)
        self.assertIn("onClick = { scroll.jumpToEnd() }", viewport)
        self.assertIn("if (following || loading.isVisible) View.INVISIBLE else View.VISIBLE", viewport)

    def test_subagent_box_reuses_the_left_marker_style_without_a_frame(self):
        source = (SOURCES / "TranscriptPanelView.kt").read_text(encoding="utf-8")
        self.assertIn(".drawBehind", source)
        self.assertIn("Size(6.dp.toPx(), size.height)", source)
        self.assertNotIn(".border(", source)

    def test_section_boundaries_have_no_archive_open_buttons(self):
        source = (SOURCES / "IntentHistoryController.kt").read_text(encoding="utf-8")
        section = source.split("if (block.command != null)", 1)[1].split("else if (block.order == 1)", 1)[0]
        self.assertIn("IntentHistorySectionView", section)
        self.assertNotIn("Button(", section)
        self.assertNotIn("setOnClickListener", section)
        self.assertNotIn("intent_section_open", source)

    def test_initial_history_publishes_all_readers_once_before_reveal(self):
        source = (SOURCES / "IntentHistoryController.kt").read_text(encoding="utf-8")
        request = source.split("internal fun ActivityConversation.requestUnifiedHistory(", 1)[1]
        request = request.split("internal fun ActivityConversation.renderUnifiedHistory(", 1)[0]
        self.assertNotIn("publishUnifiedArchive", source)
        self.assertEqual(request.count("renderUnifiedHistory(anchor)"), 1)
        self.assertIn('/context?complete=true', request)
        self.assertIn('state.reader.document(', request)
        for read in ('val context = document?', 'state.reader.document(', 'oldDetails.refresh(',
                     'val inputs = document?', 'val events = document?', 'questionDetails.read('):
            self.assertLess(request.index(read), request.index("renderUnifiedHistory(anchor)"))
        self.assertLess(request.index("renderUnifiedHistory(anchor)"), request.index("viewport.showPreparedHistory()"))

    def test_user_action_history_has_purple_user_icon_and_localized_description(self):
        controller = (SOURCES / "IntentHistoryController.kt").read_text(encoding="utf-8")
        view = (SOURCES / "IntentHistoryActivityView.kt").read_text(encoding="utf-8")
        self.assertIn('"user_action" -> FactoryStyle.PURPLE', controller)
        self.assertIn("val userIcon = orderHeader || color == FactoryStyle.PURPLE", view)
        self.assertIn("if (userIcon) R.drawable.ic_user else R.drawable.ic_factory", view)
        self.assertIn("if (orderHeader) context.getString(R.string.intent_history_order)", view)
        self.assertIn('else if (userIcon) context.getString(R.string.user_action_required) else "Factory"', view)
        import xml.etree.ElementTree as ET
        main = SOURCES.parents[3]
        for folder in ("values", "values-en"):
            resources = ET.parse(main / "res" / folder / "strings.xml").getroot()
            self.assertTrue(resources.find("string[@name='user_action_required']").text)
        vector = ET.parse(main / "res/drawable/ic_user.xml").getroot()
        self.assertTrue(vector.findall("path"))

    def test_native_tool_rows_have_dialog_file_and_live_output_bindings(self):
        source = (SOURCES / "IntentHistoryController.kt").read_text(encoding="utf-8")
        render = source.split("internal fun ActivityConversation.renderUnifiedHistory(", 1)[1]
        native = render.split("for (row in IntentHistoryProjection.merge(owned, blocks, questions))", 1)[1]
        native = native.split("val block = requireNotNull(row.fact)", 1)[0]
        for binding in ("expandedTranscriptBlocks", "toolLinks(source)", "fileLinks(source)", ".execution(state.commands[source])"):
            self.assertIn(binding, native)
        self.assertIn("toolOutput?.refresh(owned)", render)

    def test_native_and_generic_forms_use_shared_reply_controls_not_phase_locks(self):
        source = (SOURCES / "IntentHistoryController.kt").read_text(encoding="utf-8")
        composer = source.split("internal fun ActivityConversation.updateUnifiedComposer()", 1)[1]
        composer = composer.split("internal fun ", 1)[0]
        for binding in ("IntentHistoryProjection.replyQuestions", "resolvedQuestions(flow)",
                        "updateQuestionTool(flow, openQuestions)", "updateInlineQuestions("):
            self.assertIn(binding, composer)
        self.assertNotIn("if (mode == IntentHistoryPolicy.Mode.ANSWER", composer)
        self.assertIn('else if (openQuestions.isNotEmpty()) "Antwort benötigt"', composer)
        self.assertIn("if (reply == null) it.action(intentHistoryPromptLabel(mode), blocked, false)", composer)
        self.assertLess(composer.index("updateQuestionTool(flow, openQuestions)"),
                        composer.index("if (reply == null) it.action"))
        generic = (SOURCES / "ActivityConversationProjection.kt").read_text(encoding="utf-8")
        helper = generic.split("internal fun ActivityConversation.updateInlineQuestions(", 1)[1]
        helper = helper.split("internal fun ", 1)[0]
        for action in ("questionDrafts.forEach", "questions.removeAllViews()", "inlineQuestion(q, questions)"):
            self.assertIn(action, helper)


if __name__ == "__main__":
    unittest.main()
