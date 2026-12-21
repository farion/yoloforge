package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class KotlinInteropRegressionTest {
    @Test
    fun escapeIsPinnedToCommandAndRejectsClockRollbackAndTimeout() {
        val escape = DoubleEscape()
        assertFalse(escape.press("first", 10))
        assertFalse(escape.press("second", 11))
        assertTrue(escape.press("second", 12))
        assertFalse(escape.press("second", 13))
        assertFalse(escape.armed("second", 12))
        assertFalse(escape.press("second", 100))
        assertFalse(escape.armed("second", 2_100))
    }

    @Test
    fun deliveredDraftDoesNotEraseNewTextOrAttachments() {
        val draft = JSONObject().put("text", "sent").put("images", JSONArray())
        val content = JSONObject().put("text", "sent")
        val attachments = JSONObject()
        assertTrue(SentDraft.matches(draft, content, attachments, "text"))
        draft.put("text", "edited while sending")
        assertFalse(SentDraft.matches(draft, content, attachments, "text"))
        draft.put("text", "sent").put("images", JSONArray().put(JSONObject().put("id", "new")))
        assertFalse(SentDraft.matches(draft, content, attachments, "text"))
    }

    @Test
    fun repeatedKeyDownAndKeyUpNeverSubmitAgain() {
        assertEquals("queue", PromptDelivery.shortcut(false, false, false, false, true, 0))
        for (down in listOf(false, true)) {
            assertNull(PromptDelivery.shortcut(false, false, false, false, down, 1))
        }
        assertNull(PromptDelivery.shortcut(false, false, false, false, false, 0))
        assertEquals("/v1/directs/chat/idle/prompt", PromptDelivery.target("/v1/directs/chat/prompt", "steer"))
        assertNull(PromptDelivery.target(null, "queue"))
    }
}
