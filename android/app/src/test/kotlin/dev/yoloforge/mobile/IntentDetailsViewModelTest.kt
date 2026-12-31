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
            assertTrue(model.state.value.loading)
            gate.complete(IntentHistoryPage(listOf(entry("first")), 10))
            runCurrent()
            model.loadHistory()
            runCurrent()
            model.loadHistory()
            runCurrent()
            assertEquals(listOf(0L, 10L), calls)
            assertEquals(listOf("first", "older"), model.state.value.entries.map { it.message })
            assertNull(model.state.value.before)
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
            assertEquals(10L, model.state.value.before)
            assertEquals(listOf(entry("first")), model.state.value.entries)
            assertEquals("Verlauf konnte nicht geladen werden.", model.state.value.historyError)
            assertFalse(model.state.value.loading)
            runCurrent()
            assertEquals(2, calls)
            model.loadHistory()
            runCurrent()
            assertEquals(3, calls)
            assertNull(model.state.value.historyError)
            assertEquals(2, model.state.value.entries.size)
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
            assertEquals(listOf(entry("new")), model.state.value.entries)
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
            assertTrue(model.state.value.loaded)
            assertTrue(model.state.value.modelFailed)
            assertEquals(listOf(entry("ready")), model.state.value.entries)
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
