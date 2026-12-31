package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class DirectActionTest {
    @Test
    fun keepOpenAppliesAcrossAnswersOnlyInTheSameFactoryChat() {
        val saved = DirectAction.keepOpenKey("factory", "chat")
        DevicePreferencesFormat.validateValues(mapOf(saved to true))
        for (answer in listOf("first", "second")) {
            val chat = DirectAction.followUpChat("/v1/directs/chat/finish/intent/$answer")!!
            assertEquals(saved, DirectAction.keepOpenKey("factory", chat))
        }
        assertNotEquals(saved, DirectAction.keepOpenKey("other", "chat"))
        assertNotEquals(saved, DirectAction.keepOpenKey("factory", "other"))
    }

    @Test
    fun onlySuccessfulArchiveClosesTheMatchingChat() {
        val result = JSONObject().put("id", "chat").put("state", "archived")
        assertTrue(DirectAction.closesChat(result, "chat"))
        assertFalse(DirectAction.closesChat(result, "other"))
        assertFalse(DirectAction.closesChat(result, null))
        assertFalse(DirectAction.closesChat(result.put("state", "open"), "chat"))
    }

    @Test
    fun followUpReceiptSurvivesArchiveAndOnlyReplacesItsAnswer() {
        val direct = JSONObject()
        val first = ConversationHistory.Message("command", JSONObject().put("id", "answer"), 7, 1)
        val second = ConversationHistory.Message("command", JSONObject(), 8, 2)
        assertNull(DirectAction.created(direct, DirectAction.answerId(first)))
        val links =
            JSONObject().put("answer", JSONObject().put("ticket_id", "one").put("title", "Fix"))
        direct.put("follow_ups", links).put("state", "archived")
        val restored = JSONObject(direct.toString())
        assertEquals(
            DirectAction.Created("one", "Fix"),
            DirectAction.created(restored, DirectAction.answerId(first)),
        )
        assertNull(DirectAction.created(restored, DirectAction.answerId(second)))
        links.put("command/8", JSONObject().put("ticket_id", "two").put("title", "Fix"))
        assertEquals("two", DirectAction.created(direct, DirectAction.answerId(second))?.ticket)
        assertEquals("one", DirectAction.created(direct, DirectAction.answerId(first))?.ticket)
    }

    @Test
    fun releaseDeferralSurvivesReloadButDoesNotDismissTheNextTurn() {
        assertFalse(DirectAction.releaseDeferred(null))
        assertFalse(DirectAction.releaseDeferred(JSONObject()))
        val direct = JSONObject().put("current_command_id", "turn")
        assertFalse(DirectAction.releaseDeferred(direct))
        direct.put("deferred_release_command_id", "turn")
        assertTrue(DirectAction.releaseDeferred(JSONObject(direct.toString())))
        direct.put("current_command_id", "next")
        assertFalse(DirectAction.releaseDeferred(direct))
    }

    @Test
    fun followUpArchiveQuestionTargetsOnlyTheConfirmedSourceChat() {
        assertEquals(
            "chat",
            DirectAction.followUpChat("/v1/directs/chat/finish/intent/none/without-changes"),
        )
        assertEquals(
            "other",
            DirectAction.followUpChat("/v1/directs/other/finish/intent/command/with-changes"),
        )
        assertNull(DirectAction.followUpChat("/v1/tasks/submit"))
        assertNull(DirectAction.followUpChat("/v1/directs/chat/archive"))
        assertNull(
            DirectAction.followUpChat("/v1/directs/chat/finish/intent/none/without-changes/extra")
        )
    }

    @Test
    fun followUpOpeningDoesNotConsumeTheLinkAndDeliveryKeepsItsOwnIdentity() {
        val action = requireNotNull(DirectAction.parse("Auftrag\n\n" + DirectActionTest.INTENT))
        assertFalse(action.consumeOnOpen())
        val pending =
            JSONObject()
                .put("path", "/v1/directs/chat/finish/intent/none/without-changes")
                .put("direct_action", "direct-action/server/chat/message")
        val restored = JSONObject(pending.toString())
        assertEquals("direct-action/server/chat/message", DirectAction.confirmedFollowUp(restored))
        assertEquals("", DirectAction.confirmedFollowUp(JSONObject()))
        assertEquals(
            "",
            DirectAction.confirmedFollowUp(
                JSONObject(pending.toString()).put("path", "/v1/tasks/submit")
            ),
        )
        assertEquals(
            "",
            DirectAction.confirmedFollowUp(JSONObject().put("path", pending.getString("path"))),
        )
    }

    @Test
    fun unavailableActionsAreRemovedAndOnlyLatestReplyCanOfferOne() {
        val text = "Weiter.\n\n" + DirectActionTest.INTENT
        val answer = JSONObject().put("type", "assistant").put("finish", "stop").put("text", text)
        val user = JSONObject().put("type", "user").put("text", "Weiter")
        val idle = JSONObject().put("type", "idle")
        assertEquals("Weiter.", DirectAction.visible(text, null))
        assertEquals(
            0,
            DirectAction.latestMessage(mutableListOf<JSONObject>(answer, idle)).toLong(),
        )
        assertEquals(
            -1,
            DirectAction.latestMessage(mutableListOf<JSONObject>(answer, user, idle)).toLong(),
        )
        assertEquals(
            -1,
            DirectAction.latestMessage(
                    mutableListOf<JSONObject>(
                        answer,
                        JSONObject().put("type", "assistant").put("text", "Noch am Arbeiten"),
                    )
                )
                .toLong(),
        )
        assertEquals(
            2,
            DirectAction.latestMessage(mutableListOf<JSONObject>(answer, user, answer, idle))
                .toLong(),
        )
    }

    @Test
    fun opensOnlyTheExactTerminalActionAndKeepsTheBrief() {
        val brief = "Suche verbessern\n\nErgebnisliste nach Datum sortieren."
        val intent = requireNotNull(DirectAction.parse(brief + "\n\n" + DirectActionTest.INTENT))
        assertEquals(DirectAction.Kind.FOLLOW_UP, intent.kind)
        assertEquals(brief, intent.brief)
        assertEquals(brief, DirectAction.visible(intent.source, intent))
        assertEquals(
            DirectAction.Kind.RELEASE,
            requireNotNull(DirectAction.parse("Bereit.\r\n\r\n" + DirectActionTest.RELEASE)).kind,
        )
        assertNull(DirectAction.parse("```md\n" + brief + "\n\n" + DirectActionTest.INTENT))
        assertNull(DirectAction.parse(brief + "\n" + DirectActionTest.INTENT))
        assertEquals("Weiterer Text", DirectAction.blocks("$brief\n\n$INTENT\nWeiterer Text").tail)
        assertNull(
            DirectAction.parse(
                brief +
                    "\n\n" +
                    DirectActionTest.INTENT.replace("/follow-up", "/follow-up?project=other")
            )
        )
    }

    @Test
    fun sixOffersKeepTheirBriefDraftAndReceiptAcrossReloadsInAnyOrder() {
        val links = JSONObject()
        val chat = JSONObject().put("follow_ups", links)
        val drafts = mutableSetOf<String>()
        val answers =
            listOf("a", "b").associateWith { id ->
                JSONObject()
                    .put("id", id)
                    .put("type", "assistant")
                    .put("finish", "stop")
                    .put("text", (0..2).joinToString("\r\n\r\n") { "$id-$it\r\n\r\n$INTENT" })
            }
        for (i in listOf(4, 2, 0, 3, 1, 5)) {
            val id = if (i < 3) "a" else "b"
            val offer = DirectAction.offers(JSONObject(answers.getValue(id).toString()), id)[i % 3]
            assertEquals("$id-${i % 3}", offer.brief)
            assertNull(DirectAction.created(JSONObject(chat.toString()), offer.key))
            assertTrue(
                drafts.add(IntentDraftState.key("server", "project", "chat", null, offer.key))
            )
            links.put(offer.key, JSONObject().put("ticket_id", "ticket-${offer.brief}"))
        }
        for ((id, message) in answers) {
            val offers = DirectAction.offers(message, id)
            assertEquals(listOf("$id#follow-up:0", "$id#follow-up:1", id), offers.map { it.key })
            for (offer in offers) assertEquals(
                "ticket-${offer.brief}",
                DirectAction.created(JSONObject(chat.toString()), offer.key)?.ticket,
            )
        }
    }

    @Test
    fun onlyCompletedAssistantRepliesOfferActions() {
        val message =
            JSONObject()
                .put("type", "assistant")
                .put(
                    "content",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("type", "text")
                                .put("text", "Bereit.\n\n" + DirectActionTest.RELEASE)
                        ),
                )
        assertNull(DirectAction.fromMessage(message))
        assertNull(DirectAction.fromMessage(message.put("finish", "tool-calls")))
        assertEquals(
            DirectAction.Kind.RELEASE,
            requireNotNull(DirectAction.fromMessage(message.put("finish", "stop"))).kind,
        )
        assertNull(DirectAction.fromMessage(message.put("type", "user")))
    }

    @Test
    fun labelPaddingFromAndroidScreenshotStillOffersTheAction() {
        val brief =
            "Blockierten Chat automatisch freigeben\n\nBeendete Läufe blockieren keine weiteren Prompts."
        for (padding in arrayOf<String>(" ", "  ", "\t")) {
            val text =
                (brief +
                    "\n\n[" +
                    padding +
                    "Folge-Intent erstellen" +
                    padding +
                    "](yoloforge://direct/follow-up)")
            val message =
                JSONObject()
                    .put("type", "assistant")
                    .put("finish", "stop")
                    .put(
                        "content",
                        JSONArray().put(JSONObject().put("type", "text").put("text", text)),
                    )
            val action = requireNotNull(DirectAction.fromMessage(message))
            assertNotNull(action)
            assertEquals(DirectAction.Kind.FOLLOW_UP, action.kind)
            assertEquals(brief, action.brief)
            assertEquals(brief, DirectAction.visible(text, action))
            assertNull(DirectAction.fromMessage(message.put("finish", "tool-calls")))
            assertNull(DirectAction.parse(text.replace("/follow-up", "/follow-up?project=other")))
            assertNull(DirectAction.parse("```md\n" + text))
            assertNull(DirectAction.parse("> " + text.replace("\n", "\n> ")))
            assertEquals(brief, DirectAction.parse(text + "\nWeiterer Text")?.brief)
        }
        assertEquals(
            DirectAction.Kind.RELEASE,
            requireNotNull(
                    DirectAction.parse("Bereit.\n\n[ Release anlegen ](yoloforge://direct/release)")
                )
                .kind,
        )
        assertNull(
            DirectAction.parse(brief + "\n\n[ Release anlegen ](yoloforge://direct/follow-up)")
        )
    }

    companion object {
        private const val INTENT: String = "[Folge-Intent erstellen](yoloforge://direct/follow-up)"
        private const val RELEASE: String = "[Release anlegen](yoloforge://direct/release)"
    }
}
