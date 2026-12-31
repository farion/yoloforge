package dev.yoloforge.mobile

import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class IntentDetailsViewModelTest {
    @Test
    fun completeReadUsesOneDocumentForHistoryPromptAndModel() {
        val calls = mutableListOf<String>()
        val details =
            CompleteIntentDetails.read("intent") { path ->
                calls += path
                document()
            }
        assertEquals(listOf("/v1/desktop/intents/intent/context?complete=true"), calls)
        assertEquals("Vollständiger Prompt", IntentText.prompt(details.payload))
        assertEquals("model", details.model?.getString("access_id"))
        assertEquals(
            listOf("neu\nDetails", "Diskussion offen", "alt", "unbekannt"),
            details.history.entries.map { it.message },
        )
        assertNull(details.history.next)
    }

    @Test
    fun completeReadRejectsAnotherIntentAndEveryTruncatedSection() {
        for (section in listOf("context", "inputs", "history")) {
            val raw = document()
            raw.getJSONObject(section).put("next_before", 9)
            assertThrows(IllegalStateException::class.java) {
                CompleteIntentDetails.read("intent") { raw }
            }
        }
        assertThrows(IllegalStateException::class.java) {
            CompleteIntentDetails.read("other") { document() }
        }
    }

    @Test
    fun reuseRequiresThePublishedHistoryAndMatchingIntentRevision() {
        val raw = document()
        val payload = raw.getJSONObject("payload")
        val published =
            IntentHistoryState().apply {
                details = IntentHistoryDetails(payload, raw.getJSONObject("settings"))
                events[1] = JSONObject().put("message", "alt")
                events[2] = JSONObject().put("message", "neu")
            }
        assertNull(CompleteIntentDetails.cached(payload, published, true))
        published.publish(
            ConversationHistory.Page(emptyList(), hasOlder = false, confirmedEmpty = true)
        )
        assertNull(CompleteIntentDetails.cached(payload, published, false))
        assertNull(CompleteIntentDetails.cached(JSONObject("""{"id":"other"}"""), published, true))
        assertNull(
            CompleteIntentDetails.cached(
                JSONObject("""{"id":"intent","revision":4}"""),
                published,
                true,
            )
        )
        val details = requireNotNull(CompleteIntentDetails.cached(payload, published, true))
        assertEquals(listOf("neu", "alt"), details.history.entries.map { it.message })
        assertNull(details.history.next)
        assertEquals("model", details.model?.getString("access_id"))
    }

    private fun document() =
        JSONObject(
            """
            {
              "context": {"intent":{"id":"intent","revision":3}, "next_before":null},
              "payload": {"id":"intent","revision":3,"prompt":"Vollständiger Prompt"},
              "inputs": {"entries":[], "next_before":null},
              "settings": {"revision":3,"models":{"implementer":{"access_id":"model"}}},
              "history": {"entries":[{"message":"neu","log":"Details"},{"message":"Diskussion offen"},{"message":"alt"},"unbekannt"],"next_before":null}
            }
            """
        )

    private fun entry(message: String) =
        IntentHistoryEntry(123, message, "warning", "prompt", "command")

    private fun reader(
        history: suspend (Long) -> IntentHistoryPage,
        models: suspend () -> JSONObject? = { null },
    ) =
        object : IntentDetailsReader {
            override suspend fun history(before: Long) = history.invoke(before)

            override suspend fun models() = models.invoke()
        }

    @Test
    fun draftDoesNotOfferOrReadHistoryAndCanStillLoadItsModel() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = IntentDetailsViewModel()
            val selection = JSONObject().put("access_id", "draft-model")
            model.open(
                reader({ error("No history for drafts") }, { selection }),
                autoHistory = false,
                model = true,
                history = false,
            )
            model.loadHistory()
            runCurrent()
            assertNull(model.state.value.history.before)
            assertEquals(selection, model.state.value.model)
            model.close()
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun projectionKeepsLiteralMessagesAndOnlySuppressesTheExistingDiscussionOpenNote() {
        val raw =
            JSONObject()
                .put(
                    "entries",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("message", "**literal**\nsecond")
                                .put("created_unix_ms", 123)
                                .put("level", "error")
                                .put("factory_order", "prompt")
                                .put("command_id", "cmd")
                        )
                        .put(JSONObject().put("message", IntentFlow.DISCUSSION_OPEN_NOTE))
                        .put("not-an-entry"),
                )
                .put("next_before", 5)
        val page = IntentDetailsRepository.historyPage(raw, 10)
        assertEquals(5L, page.next)
        assertEquals(
            listOf(IntentHistoryEntry(123, "**literal**\nsecond", "error", "prompt", "cmd")),
            page.entries,
        )
    }

    @Test
    fun paginationOnlyAcceptsStrictlyOlderPositiveCursors() {
        for ((before, next, expected) in
            listOf(
                Triple(0L, 5L, 5L),
                Triple(10L, 5L, 5L),
                Triple(5L, 5L, null),
                Triple(4L, 5L, null),
                Triple(10L, 0L, null),
                Triple(10L, -1L, null),
            )) {
            assertEquals(
                expected,
                IntentDetailsRepository.historyPage(
                        JSONObject().put("entries", JSONArray()).put("next_before", next),
                        before,
                    )
                    .next,
            )
        }
    }

    @Test
    fun openingWithoutAutomaticReadsIsIdleAndConcurrentLoadClicksDoNotDuplicatePages() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val calls = ArrayList<Long>()
            val gate = CompletableDeferred<IntentHistoryPage>()
            val model = IntentDetailsViewModel()
            model.open(
                reader({ before ->
                    calls.add(before)
                    if (before == 0L) gate.await()
                    else IntentHistoryPage(listOf(entry("older")), null)
                }),
                false,
                false,
            )
            assertTrue(calls.isEmpty())
            model.loadHistory()
            model.loadHistory()
            runCurrent()
            assertEquals(listOf(0L), calls)
            assertTrue(model.state.value.history.loading)
            gate.complete(IntentHistoryPage(listOf(entry("first")), 10))
            runCurrent()
            model.loadHistory()
            runCurrent()
            model.loadHistory()
            runCurrent()
            assertEquals(listOf(0L, 10L), calls)
            assertEquals(
                listOf("first", "older"),
                model.state.value.history.entries.map { it.message },
            )
            assertNull(model.state.value.history.before)
            model.close()
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun failedOlderPageKeepsRowsAndCursorUntilAnExplicitRetry() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            var calls = 0
            val model = IntentDetailsViewModel()
            model.open(
                reader({
                    when (++calls) {
                        1 -> IntentHistoryPage(listOf(entry("first")), 10)
                        2 -> throw IOException("offline")
                        else -> IntentHistoryPage(listOf(entry("older")), null)
                    }
                }),
                true,
                false,
            )
            runCurrent()
            model.loadHistory()
            runCurrent()
            assertEquals(2, calls)
            assertEquals(10L, model.state.value.history.before)
            assertEquals(listOf(entry("first")), model.state.value.history.entries)
            assertEquals("Verlauf konnte nicht geladen werden.", model.state.value.history.error)
            assertFalse(model.state.value.history.loading)
            runCurrent()
            assertEquals(2, calls)
            model.loadHistory()
            runCurrent()
            assertEquals(3, calls)
            assertNull(model.state.value.history.error)
            assertEquals(2, model.state.value.history.entries.size)
            model.close()
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun oldPageCompletionCannotOverwriteAnotherIntentsReadState() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = IntentDetailsViewModel()
            val old = CompletableDeferred<IntentHistoryPage>()
            model.open(reader({ withContext(NonCancellable) { old.await() } }), true, false)
            runCurrent()
            model.open(reader({ IntentHistoryPage(listOf(entry("new")), null) }), true, false)
            runCurrent()
            old.complete(IntentHistoryPage(listOf(entry("old")), null))
            runCurrent()
            assertEquals(listOf(entry("new")), model.state.value.history.entries)
            model.close()
            model.loadHistory()
            assertEquals(IntentDetailReads(), model.state.value)
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun modelFailureDoesNotBlockHistoryAndUnsupportedOptionalModelsStayEmpty() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = IntentDetailsViewModel()
            model.open(
                reader(
                    { IntentHistoryPage(listOf(entry("ready")), null) },
                    { throw IOException() },
                ),
                true,
                true,
            )
            runCurrent()
            assertTrue(model.state.value.history.loaded)
            assertTrue(model.state.value.modelFailed)
            assertEquals(listOf(entry("ready")), model.state.value.history.entries)
            model.open(reader({ error("History not requested") }), false, true)
            runCurrent()
            assertNull(model.state.value.model)
            assertFalse(model.state.value.modelFailed)
            model.close()
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun repositoryInvokesBothTransportBoundariesOffTheCallingThread() = runBlocking {
        val caller = Thread.currentThread()
        val repository =
            IntentDetailsRepository(
                { before ->
                    assertNotSame(caller, Thread.currentThread())
                    assertEquals(4, before)
                    JSONObject().put("entries", JSONArray()).put("next_before", 2)
                },
                {
                    assertNotSame(caller, Thread.currentThread())
                    JSONObject().put("implementer", JSONObject().put("access_id", "model"))
                },
            )
        assertEquals(2L, repository.history(4).next)
        assertEquals("model", repository.models()!!.getString("access_id"))
    }
}
