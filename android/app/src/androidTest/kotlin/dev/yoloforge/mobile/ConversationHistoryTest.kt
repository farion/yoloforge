package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test


class ConversationHistoryTest {
    @Test
    fun conversationReplacesExcerptOnceArchiveMessagesArrive() {
        DelayedFactory().use { factory ->
            factory.reply(
                ConversationHistoryTest.Companion.WINDOW,
                200,
                ConversationHistoryTest.Companion.EMPTY
            )
            factory.reply(
                ConversationHistoryTest.Companion.EXCERPT, 200,
                "{\"messages\":[{\"id\":\"excerpt-id\",\"kind\":\"assistant\",\"text\":\"Auszug\"}]}"
            )
            factory.reply(
                ConversationHistoryTest.Companion.WINDOW + "&after=0",
                200,
                ConversationHistoryTest.Companion.COMPLETE
            )
            val history = ConversationHistory.Reader()
            val client = Api(factory.endpoint(), "test-key")
            val sources = mutableListOf<String>("run")
            val excerpt = history.read(client, sources, false, "")
            assertEquals("Auszug", excerpt.messages().get(0).value().getString("text"))
            val archived = history.read(client, sources, false, "")
            assertEquals(1, archived.messages().size.toLong())
            assertEquals(
                "Vollständige Nachricht",
                archived.messages().get(0).value().getString("text")
            )
            assertEquals(
                1,
                factory.count(ConversationHistoryTest.Companion.WINDOW + "&after=0").toLong()
            )

        }
    }

    @Test
    fun conversationConfirmsEmptyOnlyAfterExcerptSucceeds() {
        DelayedFactory().use { factory ->
            factory.reply(
                ConversationHistoryTest.Companion.WINDOW,
                200,
                ConversationHistoryTest.Companion.CLOSED_EMPTY
            )
            factory.reply(ConversationHistoryTest.Companion.EXCERPT, 503, "{}")
            val history = ConversationHistory.Reader()
            val client = Api(factory.endpoint(), "test-key")
            val sources = mutableListOf<String>("run")
            assertFalse(history.read(client, sources, false, "").confirmedEmpty())
            factory.reply(ConversationHistoryTest.Companion.EXCERPT, 200, "null")
            assertTrue(history.read(client, sources, false, "").confirmedEmpty())
            assertEquals(1, factory.count(ConversationHistoryTest.Companion.WINDOW).toLong())
            assertEquals(2, factory.count(ConversationHistoryTest.Companion.EXCERPT).toLong())

        }
    }

    @Test
    fun emptyContinuationUsesPreviousWindowWithMessages() {
        DelayedFactory().use { factory ->
            factory.reply(
                "GET /v1/commands/tail/archive/window?conversation=true",
                200,
                ConversationHistoryTest.Companion.CLOSED_EMPTY
            )
            factory.reply("GET /v1/commands/tail/excerpt", 200, "null")
            factory.reply(
                ConversationHistoryTest.Companion.WINDOW,
                200,
                ConversationHistoryTest.Companion.COMPLETE
            )
            val page = ConversationHistory.Reader().read(
                Api(factory.endpoint(), "test-key"),
                mutableListOf<String>("run", "tail"),
                false,
                ""
            )
            assertFalse(page.confirmedEmpty())
            assertFalse(page.hasOlder())
            assertEquals(1, page.messages().size.toLong())
            assertEquals("run", page.messages().get(0).source())

        }
    }

    @Test
    fun rearchivedPromptLoadsItsOwnCommandDetailsAndRetriesTemporaryFailure() {
        DelayedFactory().use { factory ->
            val context = "GET /v1/commands/run/execution-context"
            factory.reply(
                "GET /v1/commands/tail/archive/window?conversation=true", 200, """
                {"next_after":2,"latest_sequence":2,"status":{"final_scan_complete":true},"entries":[
                    {"sequence":1,"message":{"id":"msg_factory_run","type":"user","text":"Original instructions runner"}},
                    {"sequence":2,"message":{"id":"native","type":"user","text":"Original instructions runner"}}]}
                
                """.trimIndent()
            )
            factory.reply(context, 503, "{}")
            val history = ConversationHistory.Reader(true)
            val client = Api(factory.endpoint(), "test-key")
            val sources = mutableListOf<String>("run", "tail")
            val initial = history.read(client, sources, false, "")
            assertEquals(2, initial.messages().size.toLong())
            assertTrue(initial.prompts().isEmpty())
            factory.reply(
                context, 200, """
                {"command":{"id":"run","agent_spec":{"prompt":"Original instructions","user_prompt":"Original"}}}
                
                """.trimIndent()
            )
            val recovered = history.read(client, sources, false, "")
            assertEquals(1, recovered.prompts().size.toLong())
            assertEquals(
                TranscriptPrompt.Parts("Original", " instructions runner"),
                requireNotNull(recovered.prompts().get("msg_factory_run"))
                    .split(recovered.messages().get(0).value().getString("text"))
            )
            assertEquals(recovered.prompts(), history.read(client, sources, false, "").prompts())
            assertEquals(2, factory.count(context).toLong())
            assertEquals(0, factory.count("GET /v1/commands/tail/execution-context").toLong())

        }
    }

    companion object {
        private const val WINDOW: String = "GET /v1/commands/run/archive/window?conversation=true"
        private const val EXCERPT: String = "GET /v1/commands/run/excerpt"
        private const val EMPTY: String = "{\"next_after\":0,\"entries\":[]}"
        private const val CLOSED_EMPTY: String =
            "{\"status\":{\"final_scan_complete\":true},\"next_after\":0,\"entries\":[]}"
        private val COMPLETE: String = """
        {"next_after":1,"latest_sequence":1,"status":{"final_scan_complete":true},"entries":[
            {"sequence":1,"message":{"id":"result","type":"assistant","text":"Vollständige Nachricht"}}]}
        
        """.trimIndent()

    }
}

