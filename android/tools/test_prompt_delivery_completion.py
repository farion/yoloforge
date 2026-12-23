"""Transport completion must release the cached composer without another read."""
from pathlib import Path
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


class PromptDeliveryCompletionTest(unittest.TestCase):
    def test_completion_refreshes_the_composer_after_releasing_the_transport(self):
        source = (SOURCES / "ActivityDeliveryTransport.kt").read_text(encoding="utf-8")
        completion = source.rsplit("finally {", 1)[1]
        self.assertIn("refreshPromptAvailability()", completion)
        self.assertLess(completion.index("deliveryInFlight = false"),
                        completion.index("refreshPromptAvailability()"))

    def test_refresh_uses_cached_question_intent_and_chat_state_without_requests(self):
        source = (SOURCES / "ActivityConversationControls.kt").read_text(encoding="utf-8")
        refresh = source.split("internal fun ActivityConversation.refreshPromptAvailability()", 1)[1]
        refresh = refresh.split("\ninternal fun ", 1)[0]
        for action in ("updateUnifiedComposer()", "updateReplyAction()", "showNormalPrompt()"):
            self.assertIn(action, refresh)
        for request in ("request(", "refresh(", "refresh()", "requestSnapshot(", "api("):
            self.assertNotIn(request, refresh)

    def test_new_prompts_get_a_new_request_instead_of_the_restored_draft_identity(self):
        source = (SOURCES / "ActivitySessionDrafts.kt").read_text(encoding="utf-8")
        self.assertIn('newRequest().put("prompt", value)', source)


if __name__ == "__main__":
    unittest.main()
