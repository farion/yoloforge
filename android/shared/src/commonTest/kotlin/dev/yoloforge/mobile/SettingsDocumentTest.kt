package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotSame
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@OptIn(ExperimentalCoroutinesApi::class)
class SettingsDocumentTest {
    private fun document(text: String) = Json.parseToJsonElement(text) as JsonObject

    @Test
    fun invalidationDuringReadIsRetainedUntilTheNextOpening() = runTest {
        val state = SettingsDocumentStore(backgroundScope).document("a", "/settings")
        val response = CompletableDeferred<JsonObject>()
        state.load(read = { response.await() })
        runCurrent()
        state.invalidate()
        response.complete(document("""{"revision":1,"name":"old"}"""))
        runCurrent()
        state.load(read = { document("""{"revision":2,"name":"new"}""") })
        runCurrent()
        assertEquals("new", state.draft?.string("name"))
        assertFalse(state.busy)
    }

    @Test
    fun refreshDuringAnActiveReadRunsOnceAfterItFinishes() = runTest {
        val state = SettingsDocumentStore(backgroundScope).document("a", "/settings")
        val response = CompletableDeferred<JsonObject>()
        var refreshes = 0
        state.load(read = { response.await() })
        runCurrent()
        state.invalidate()
        val refresh: suspend () -> JsonObject = {
            refreshes++
            document("""{"revision":2,"name":"new"}""")
        }
        state.load(refresh)
        state.load(refresh)
        runCurrent()
        assertEquals(0, refreshes)
        response.complete(document("""{"revision":1,"name":"old"}"""))
        runCurrent()
        assertEquals(1, refreshes)
        assertEquals("new", state.draft?.string("name"))
        assertFalse(state.busy)
    }

    @Test
    fun refreshDuringSaveRunsAfterConfirmationWithoutLosingNewerEdits() = runTest {
        val state = SettingsDocumentStore(backgroundScope).document("a", "/settings")
        state.load(read = { document("""{"revision":1,"name":"old","other":false}""") })
        runCurrent()
        state.edit("name", JsonPrimitive("submitted"))
        val response = CompletableDeferred<JsonObject>()
        state.save("save") { _, _, _ -> response.await() }
        runCurrent()
        state.edit("name", JsonPrimitive("newer"))
        state.invalidate()
        state.load(read = { document("""{"revision":3,"name":"submitted","other":true}""") })
        response.complete(document("""{"revision":2,"name":"submitted","other":false}"""))
        runCurrent()
        assertFalse(state.busy)
        assertEquals("newer", state.draft?.string("name"))
        assertEquals("2", state.saved?.string("revision"))
        assertEquals("3", state.incoming?.string("revision"))
        state.reapply()
        assertEquals("newer", state.draft?.string("name"))
        assertEquals("true", state.draft?.string("other"))
        assertEquals("3", state.draft?.string("revision"))
    }

    @Test
    fun navigationReusesDraftButConnectionsAndResourcesAreIsolated() = runTest {
        val store = SettingsDocumentStore(backgroundScope)
        val first = store.document("factory-a", "/models")
        first.load(read = { document("""{"revision":1,"name":"old"}""") })
        runCurrent()
        first.edit("name", JsonPrimitive("draft"))
        assertSame(first, store.document("factory-a", "/models"))
        assertEquals("draft", first.draft?.string("name"))
        assertNotSame(first, store.document("factory-b", "/models"))
        assertNotSame(first, store.document("factory-a", "/values"))
        store.forgetConnection("factory-a")
        assertNull(store.document("factory-a", "/models").draft)
    }

    @Test
    fun repeatedOpeningDoesNotReadAgainAndForcedRefreshPreservesRevisionUntilDecision() = runTest {
        val state = SettingsDocumentStore(backgroundScope).document("a", "/settings")
        var reads = 0
        val read: suspend () -> JsonObject = {
            reads++
            document("""{"revision":$reads,"name":"remote","other":$reads}""")
        }
        state.load(read)
        runCurrent()
        state.load(read)
        runCurrent()
        assertEquals(1, reads)
        state.edit("name", JsonPrimitive("mine"))
        state.load(read, force = true)
        runCurrent()
        assertEquals("1", state.saved?.string("revision"))
        assertEquals("mine", state.draft?.string("name"))
        assertEquals("2", state.incoming?.string("revision"))
        var writes = 0
        state.save("blocked") { _, _, _ ->
            writes++
            error("must not write")
        }
        runCurrent()
        assertEquals(0, writes)
        state.reapply()
        assertNull(state.incoming)
        assertEquals("2", state.saved?.string("revision"))
        assertEquals("2", state.draft?.string("other"))
        assertEquals("mine", state.draft?.string("name"))
    }

    @Test
    fun identicalRetryReusesRequestIdAndServerConfirmationAdoptsRevision() = runTest {
        val state = SettingsDocumentStore(backgroundScope).document("a", "/settings")
        state.load(read = { document("""{"revision":1,"name":"before"}""") })
        runCurrent()
        state.edit("name", JsonPrimitive("after"))
        val ids = mutableListOf<String>()
        state.save("first") { _, _, id ->
            ids += id
            error("network interrupted")
        }
        runCurrent()
        assertFalse(state.busy)
        assertTrue(state.changed)
        assertFalse(state.confirmed)
        assertEquals("network interrupted", state.error)
        state.save("second") { _, _, id ->
            ids += id
            document("""{"revision":2,"name":"after"}""")
        }
        runCurrent()
        assertEquals(listOf("first", "first"), ids)
        assertFalse(state.changed)
        assertTrue(state.confirmed)
        assertNull(state.error)
        assertEquals("2", state.draft?.string("revision"))
    }

    @Test
    fun editsDuringWriteKeepTheirValuesButUseConfirmedServerRevision() = runTest {
        val state = SettingsDocumentStore(backgroundScope).document("a", "/settings")
        state.load(read = { document("""{"revision":1,"name":"old","other":false}""") })
        runCurrent()
        state.edit("name", JsonPrimitive("submitted"))
        val response = CompletableDeferred<JsonObject>()
        state.save("one") { _, _, _ -> response.await() }
        runCurrent()
        state.edit("name", JsonPrimitive("newer"))
        response.complete(document("""{"revision":2,"name":"submitted","other":true}"""))
        runCurrent()
        assertEquals("newer", state.draft?.string("name"))
        assertEquals("2", state.draft?.string("revision"))
        assertEquals("true", state.draft?.string("other"))
        assertEquals("submitted", state.saved?.string("name"))
        assertTrue(state.changed)
    }

    @Test
    fun discardAdoptsIncomingServerStateAndClearsConfirmation() = runTest {
        val state = SettingsDocumentStore(backgroundScope).document("a", "/settings")
        state.load(read = { document("""{"revision":1,"name":"old"}""") })
        runCurrent()
        state.edit("name", JsonPrimitive("mine"))
        val remote = document("""{"revision":2,"name":"theirs"}""")
        state.load({ remote }, force = true)
        runCurrent()
        state.discard()
        assertEquals(remote, state.draft)
        assertEquals(remote, state.saved)
        assertNull(state.incoming)
        assertFalse(state.changed)
        assertFalse(state.confirmed)
    }

    @Test
    fun explicitConflictResolutionPreservesUneditedRolesAndBudgets() = runTest {
        val state = SettingsDocumentStore(backgroundScope).document("a", "/settings")
        state.load(
            read = {
                document(
                    """{"revision":1,"roles":{"reviewer":"old","implementer":"old"},"limits":{"work":10,"memory":20}}"""
                )
            }
        )
        runCurrent()
        state.edit("roles", document("""{"reviewer":"mine","implementer":"old"}"""))
        state.edit("limits", document("""{"work":11,"memory":20}"""))
        state.receiveConflict(
            document(
                """{"revision":2,"roles":{"reviewer":"remote","implementer":"new"},"limits":{"work":10,"memory":30}}"""
            )
        )
        state.reapply()
        assertEquals(
            document(
                """{"revision":2,"roles":{"reviewer":"mine","implementer":"new"},"limits":{"work":11,"memory":30}}"""
            ),
            state.draft,
        )
    }
}
