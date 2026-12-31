package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class KotlinInteropRegressionTest {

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
}
