package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class SubmittedDraftTest {
    private fun androidObject(): JSONObject {
        // The JVM org.json dependency otherwise hides Android's JSON-null stringification.
        return object : JSONObject() {
            override fun optString(field: String?): String {
                val value = opt(field)
                return if (value == null) "" else value.toString()
            }
        }
    }

    private fun draft(): JSONObject {
        return androidObject().put("prompt", "Chat umsetzen")
            .put("include_project_knowledge", false)
            .put("requested_runner", JSONObject.NULL).put("images", JSONArray())
            .put("files", JSONArray())
    }

    private fun submitted(): JSONObject {
        return androidObject().put("prompt", "Chat umsetzen")
            .put("include_project_knowledge", false)
            .put("grill_me", false).put("requested_runner", "")
            .put("implementer", JSONObject.NULL).put("local_mcps", JSONObject.NULL)
    }

    @Test
    fun chatConversionWithAutomaticOptionsClearsTheSubmittedDraft() {
        assertTrue(
            SentDraft.matches(
                draft(),
                submitted(),
                JSONObject(),
                *SubmittedDraftTest.Companion.FIELDS
            )
        )
    }

    @Test
    fun missingNullAndEmptyOptionsAreEquivalent() {
        for (field in arrayOf<String>("requested_runner", "implementer", "local_mcps")) {
            for (local in arrayOf<Any?>(null, JSONObject.NULL, "")) {
                for (sent in arrayOf<Any?>(null, JSONObject.NULL, "")) {
                    assertTrue(
                        SentDraft.matches(
                            androidObject().put(field, local),
                            androidObject().put(field, sent), JSONObject(), field
                        )
                    )
                }
            }
        }
    }

    @Test
    fun textAndOptionEditsDuringDeliveryKeepTheDraft() {
        for (field in SubmittedDraftTest.Companion.FIELDS) {
            val changed = draft().put(
                field,
                if (field == "include_project_knowledge" || field == "grill_me") true else "changed"
            )
            assertFalse(
                field,
                SentDraft.matches(
                    changed,
                    submitted(),
                    JSONObject(),
                    *SubmittedDraftTest.Companion.FIELDS
                )
            )
        }
    }

    @Test
    fun changedAttachmentsKeepTheDraft() {
        for (field in arrayOf<String>("images", "files")) {
            val changed = draft().put(field, JSONArray().put(JSONObject().put("name", "neu")))
            assertFalse(
                SentDraft.matches(
                    changed,
                    submitted(),
                    JSONObject(),
                    *SubmittedDraftTest.Companion.FIELDS
                )
            )
            assertFalse(
                SentDraft.matches(
                    draft(),
                    submitted(),
                    changed,
                    *SubmittedDraftTest.Companion.FIELDS
                )
            )
            assertTrue(
                SentDraft.matches(
                    changed,
                    submitted(),
                    changed,
                    *SubmittedDraftTest.Companion.FIELDS
                )
            )
        }
    }

    @Test
    fun explicitModelAndMcpChoicesMustMatch() {
        val content = submitted().put("implementer", JSONObject().put("model_id", "model"))
            .put("local_mcps", JSONArray().put("mcp"))
        val local = draft().put("implementer", content.getJSONObject("implementer"))
            .put("local_mcps", content.getJSONArray("local_mcps"))
        assertTrue(
            SentDraft.matches(
                local,
                content,
                JSONObject(),
                *SubmittedDraftTest.Companion.FIELDS
            )
        )
        assertFalse(
            SentDraft.matches(
                local,
                submitted(),
                JSONObject(),
                *SubmittedDraftTest.Companion.FIELDS
            )
        )
    }

    @Test
    fun alreadyRemovedDraftIsComplete() {
        assertTrue(
            SentDraft.matches(
                null,
                submitted(),
                JSONObject(),
                *SubmittedDraftTest.Companion.FIELDS
            )
        )
    }

    companion object {
        private val FIELDS: Array<String> = arrayOf<String>(
            "prompt", "include_project_knowledge", "grill_me",
            "requested_runner", "implementer", "local_mcps"
        )
    }
}

