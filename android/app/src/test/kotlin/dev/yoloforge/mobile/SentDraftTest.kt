package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SentDraftTest {
    @Test
    fun chatIntentWithDefaultOptionsMatchesDeliveredDraft() {
        val draft =
            JSONObject()
                .put("prompt", "Suche verbessern")
                .put("include_project_knowledge", true)
                .put("requested_runner", JSONObject.NULL)
                .put("images", JSONArray())
                .put("files", JSONArray())
        val sent =
            JSONObject()
                .put("prompt", "Suche verbessern")
                .put("include_project_knowledge", true)
                .put("grill_me", false)
                .put("requested_runner", "")
                .put("implementer", JSONObject.NULL)
                .put("local_mcps", JSONObject.NULL)
        assertTrue(SentDraft.matches(draft, sent, JSONObject(), *SentDraftTest.FIELDS))
    }

    @Test
    fun absentNullAndEmptyOptionsAreEquivalent() {
        for (field in arrayOf<String>("requested_runner", "implementer", "local_mcps")) {
            for (saved in arrayOf<Any?>(null, JSONObject.NULL, "")) {
                for (sent in arrayOf<Any?>(null, JSONObject.NULL, "")) {
                    assertTrue(
                        field,
                        SentDraft.matches(
                            JSONObject().put(field, saved),
                            JSONObject().put(field, sent),
                            JSONObject(),
                            field,
                        ),
                    )
                }
            }
        }
    }

    @Test
    fun editsMadeDuringDeliveryArePreserved() {
        for (field in SentDraftTest.FIELDS) {
            val draft = JSONObject().put(field, if (field == "grill_me") true else "changed")
            val sent = JSONObject().put(field, if (field == "grill_me") false else "original")
            assertFalse(field, SentDraft.matches(draft, sent, JSONObject(), *SentDraftTest.FIELDS))
        }
        for (field in arrayOf<String>("images", "files")) {
            assertFalse(
                field,
                SentDraft.matches(
                    JSONObject().put(field, JSONArray().put("new")),
                    JSONObject(),
                    JSONObject().put(field, JSONArray().put("sent")),
                    *SentDraftTest.FIELDS,
                ),
            )
        }
    }

    @Test
    fun matchingExplicitOptionsAndAttachmentsCanBeCleared() {
        val content =
            JSONObject()
                .put("prompt", "Intent")
                .put("grill_me", true)
                .put("requested_runner", "runner")
                .put("implementer", JSONObject().put("model", "chosen"))
                .put("local_mcps", JSONArray().put("mcp"))
                .put("images", JSONArray().put("image"))
                .put("files", JSONArray().put("file"))
        assertTrue(
            SentDraft.matches(
                JSONObject(content.toString()),
                content,
                content,
                *SentDraftTest.FIELDS,
            )
        )
        assertTrue(SentDraft.matches(null, content, content, *SentDraftTest.FIELDS))
    }

    companion object {
        private val FIELDS: Array<String> =
            arrayOf<String>(
                "prompt",
                "include_project_knowledge",
                "grill_me",
                "requested_runner",
                "implementer",
                "local_mcps",
            )
    }
}
