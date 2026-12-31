package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ChatIntentTest {
    private fun request(enqueue: Boolean): JSONObject {
        return JSONObject()
            .put(
                "external",
                JSONObject()
                    .put("kind", "permission")
                    .put(
                        "payload",
                        JSONObject()
                            .put("action", "factory_direct_intent")
                            .put(
                                "metadata",
                                JSONObject()
                                    .put(
                                        "direct_intent",
                                        JSONObject()
                                            .put("title", "Suche")
                                            .put("prompt", "Nach Datum sortieren")
                                            .put("enqueue", enqueue),
                                    ),
                            ),
                    ),
            )
    }

    @Test
    fun confirmationShowsTheRequestedCreationActionWithoutClaimingSuccess() {
        for (enqueue in booleanArrayOf(false, true)) {
            val intent = requireNotNull(ChatIntent.from(request(enqueue)))
            assertEquals("Suche", intent.title)
            assertEquals("Nach Datum sortieren", intent.prompt)
            assertEquals(enqueue, intent.enqueue)
            assertEquals(
                (if (enqueue) R.string.chat_intent_enqueue else R.string.chat_intent_save_draft)
                    .toLong(),
                intent.action().toLong(),
            )
            assertTrue(intent.ticket.isEmpty())
        }
    }

    @Test
    fun onlyFactorySavedResultsOfferAReachableIntentOrDraft() {
        for (draft in booleanArrayOf(false, true)) {
            val row = request(!draft)
            row.getJSONObject("external")
                .getJSONObject("payload")
                .put("ticket_id", "saved-intent")
                .put("stage", if (draft) "draft" else "queued")
            val intent = requireNotNull(ChatIntent.from(row))
            assertEquals("saved-intent", intent.ticket)
            assertEquals(draft, intent.draft)
            assertEquals(
                (if (draft) R.string.chat_intent_draft_saved else R.string.chat_intent_saved)
                    .toLong(),
                intent.savedLabel().toLong(),
            )
        }
        val proposal = request(false)
        proposal
            .getJSONObject("external")
            .getJSONObject("payload")
            .put("action", "factory_direct_propose_finish")
        assertNull(ChatIntent.from(proposal))
        assertNull(ChatIntent.from(JSONObject()))
    }

    @Test
    fun savedLinksUseFreshHeadersAndStayInTheirOwnChat() {
        val stale = request(false).put("id", "question").put("command_id", "this-chat")
        val header =
            JSONObject()
                .put("id", "question")
                .put("command_id", "this-chat")
                .put(
                    "external",
                    JSONObject()
                        .put("kind", "permission")
                        .put(
                            "payload",
                            JSONObject()
                                .put("_factory_metadata_only", true)
                                .put("ticket_id", "saved-draft")
                                .put("stage", "draft"),
                        ),
                )
        val unrelated =
            JSONObject(header.toString()).put("id", "other").put("command_id", "other-chat")
        val links =
            ChatIntent.savedResults(
                mutableListOf<JSONObject>(stale),
                mutableListOf<JSONObject>(header, unrelated),
                mutableSetOf<String>("this-chat"),
            )
        assertEquals(1, links.size.toLong())
        assertEquals("saved-draft", requireNotNull(ChatIntent.from(links.get(0))).ticket)
    }
}
