package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@OptIn(ExperimentalCoroutinesApi::class)
class SettingsEntryEditorTest {
    @Test
    fun conflictRequiresExplicitChoiceAndKeepsOnlyEditedFieldsIncludingNewSecret() = runTest {
        val editor = SettingsEntryEditor(backgroundScope)
        editor.open(
            "MCP",
            "one",
            JsonObject(
                mapOf(
                    "revision" to JsonPrimitive(1),
                    "name" to JsonPrimitive("Old"),
                    "url" to JsonPrimitive("https://old.example"),
                )
            ),
        )
        editor.edit("name", JsonPrimitive("Mine"))
        editor.edit("key", JsonPrimitive("private"))
        editor.receiveConflict(
            JsonObject(
                mapOf(
                    "revision" to JsonPrimitive(2),
                    "name" to JsonPrimitive("Remote"),
                    "url" to JsonPrimitive("https://new.example"),
                )
            )
        )
        editor.submit({ error("Must wait for the user choice") }, {})
        assertFalse(editor.busy)
        assertNotNull(editor.incoming)
        editor.resolveConflict(true)
        assertEquals("2", editor.draft.settingsText("revision"))
        assertEquals("Mine", editor.draft.settingsText("name"))
        assertEquals("private", editor.draft.settingsText("key"))
        assertEquals("https://new.example", editor.draft.settingsText("url"))
        assertNull(editor.incoming)
        assertTrue(editor.changed)
    }

    @Test
    fun loadingServerDefaultsDoesNotCreateEditsOrOverwriteUserInput() = runTest {
        val editor = SettingsEntryEditor(backgroundScope)
        editor.open("Claude", "claude-agent", JsonObject(emptyMap()))
        editor.initialize("runner_id", JsonPrimitive("server"))
        assertFalse(editor.changed)
        editor.edit("runner_id", JsonPrimitive("mine"))
        editor.initialize("runner_id", JsonPrimitive("updated-server"))
        assertEquals("mine", editor.draft.settingsText("runner_id"))
        assertTrue(editor.changed)
    }

    @Test
    fun failedSaveKeepsSecretAndReusesRequestIdUntilInputChanges() = runTest {
        val editor = SettingsEntryEditor(backgroundScope)
        editor.open("Provider", null, JsonObject(emptyMap()))
        editor.edit("key", JsonPrimitive("private"))
        assertEquals("first", editor.stableRequestId("first"))
        editor.submit({ error("Offline") }, { error("Must not succeed") })
        runCurrent()
        assertEquals("Offline", editor.error)
        assertEquals("private", editor.draft.settingsText("key"))
        assertEquals("first", editor.stableRequestId("retry"))
        editor.edit("key", JsonPrimitive("replacement"))
        assertEquals("next", editor.stableRequestId("next"))
        editor.close()
        assertTrue(editor.confirmDiscard)
        assertEquals("replacement", editor.draft.settingsText("key"))
        editor.close(force = true)
        assertTrue(editor.draft.isEmpty())
    }

    @Test
    fun cancellingOldOperationCannotClearBusyOrOverwriteTheNextOperation() = runTest {
        val editor = SettingsEntryEditor(backgroundScope)
        val old = CompletableDeferred<JsonObject>()
        val next = CompletableDeferred<JsonObject>()
        editor.open("MCP", "one", JsonObject(emptyMap()))
        editor.submit({ old.await() }, { error("Cancelled operation must not succeed") })
        runCurrent()
        assertTrue(editor.busy)
        editor.cancelOperation()
        editor.submit({ next.await() }, {})
        runCurrent()
        assertTrue(editor.busy)
        assertNull(editor.error)
        old.complete(JsonObject(mapOf("old" to JsonNull)))
        runCurrent()
        assertTrue(editor.busy)
        next.complete(JsonObject(mapOf("new" to JsonNull)))
        runCurrent()
        assertFalse(editor.busy)
        assertNotNull((editor.result as JsonObject)["new"])
    }
}
