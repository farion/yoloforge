package dev.yoloforge.mobile

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class AdministrationMcpWritesTest {
    @Test
    fun remoteConflictLoadsTheLatestEntryButRequiresAnExplicitChoiceBeforeRetry() = runTest {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        val model = AdministrationViewModel()
        try {
            ArchiveHttpFixture().use { http ->
                http.reply("/v1/mcp/remote/one", status = 409, json = """{"error":"conflict"}""")
                http.reply(
                    "/v1/mcp/remote",
                    json =
                        """[{"id":"one","revision":2,"name":"Server","url":"https://new.example","auth":{"type":"none"}}]""",
                )
                model.bind(http.client)
                val editor = SettingsEntryEditor(backgroundScope)
                val document = model.documents.document(http.base, "/v1/mcp/local")
                editor.open(
                    "MCP",
                    "one",
                    remoteMcpEditor(
                        json(
                            """{"id":"one","revision":1,"name":"Old","url":"https://old.example","auth":{"type":"none"}}"""
                        )
                    ),
                )
                editor.edit("name", JsonPrimitive("Mine"))
                editor.edit("key", JsonPrimitive("new-private-key"))
                val input = editor.draft
                try {
                    model.writeMcp(
                        editor,
                        document,
                        true,
                        "/v1/mcp/remote/one",
                        remoteMcpPayload(input),
                    )
                    fail("A revision conflict must not be reported as a successful write")
                } catch (failure: Api.HttpFailure) {
                    assertEquals(409, failure.status)
                }
                assertEquals(input, editor.draft)
                assertEquals("2", editor.incoming?.settingsText("revision"))
                assertEquals(1, http.count("/v1/mcp/remote/one"))
                assertEquals(1, http.count("/v1/mcp/remote"))
                assertEquals(0, http.count("/v1/status"))
                editor.resolveConflict(true)
                assertEquals("Mine", editor.draft.settingsText("name"))
                assertEquals("https://new.example", editor.draft.settingsText("url"))
                val retry = remoteMcpPayload(editor.draft)
                assertEquals("2", retry.settingsText("expected_revision"))
                assertEquals("new-private-key", retry.settingsText("key"))
            }
        } finally {
            model.clear()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun authorizationFailureDoesNotFetchOrReplaceTheDraft() = runTest {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        val model = AdministrationViewModel()
        try {
            ArchiveHttpFixture().use { http ->
                http.reply("/v1/mcp/remote/one", status = 403, json = """{"error":"forbidden"}""")
                model.bind(http.client)
                val editor = SettingsEntryEditor(backgroundScope)
                val input =
                    json("""{"id":"one","revision":1,"name":"Mine","url":"https://example.com"}""")
                editor.open("MCP", "one", input)
                try {
                    model.writeMcp(
                        editor,
                        model.documents.document(http.base, "/v1/mcp/local"),
                        true,
                        "/v1/mcp/remote/one",
                        remoteMcpPayload(input),
                    )
                    fail("Authorization must remain enforced")
                } catch (failure: Api.HttpFailure) {
                    assertEquals(403, failure.status)
                }
                assertEquals(input, editor.draft)
                assertNull(editor.incoming)
                assertEquals(0, http.count("/v1/mcp/remote"))
            }
        } finally {
            model.clear()
            Dispatchers.resetMain()
        }
    }

    private fun json(value: String) = Json.parseToJsonElement(value) as JsonObject
}
