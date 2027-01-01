package dev.yoloforge.mobile

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class AdministrationViewModelTest {
    @Test
    fun lateSkillCatalogCannotReplaceTheVisibleMcpCatalog() = runTest {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        val model = AdministrationViewModel()
        val started = CountDownLatch(1)
        val release = CountDownLatch(1)
        try {
            ArchiveHttpFixture().use { http ->
                http.respond("/v1/skills") { response ->
                    started.countDown()
                    check(release.await(5, TimeUnit.SECONDS))
                    val bytes = """[{"reference":{"id":"skill","version":1}}]""".toByteArray()
                    response.responseHeaders.set("Content-Type", "application/json")
                    response.sendResponseHeaders(200, bytes.size.toLong())
                    response.responseBody.use { it.write(bytes) }
                }
                http.reply("/v1/projects/one/skills", json = """{"revision":1,"factory":[]}""")
                http.reply("/v1/mcp/local/choices", json = """[{"id":"mcp","name":"MCP"}]""")
                http.reply("/v1/projects/one/mcp/local", json = """{"revision":1,"required":[]}""")
                model.bind(http.client)
                model.enter(JSONObject("""{"id":"one"}"""))
                model.open(AdministrationSection.Skills)
                val skills = requireNotNull(model.current)
                assertTrue(withContext(Dispatchers.IO) { started.await(5, TimeUnit.SECONDS) })
                model.open(AdministrationSection.Mcps)
                val mcps = requireNotNull(model.current)
                await(mcps)
                assertEquals("mcp", (model.choices.single() as JsonObject).settingsText("id"))
                release.countDown()
                await(skills)
                assertNull(skills.error)
                assertSame(mcps, model.current)
                assertEquals("mcp", (model.choices.single() as JsonObject).settingsText("id"))
                model.open(AdministrationSection.Skills)
                assertEquals(
                    "skill",
                    (model.choices.single() as JsonObject)
                        .settingsObject("reference")
                        .settingsText("id"),
                )
                assertEquals(1, http.count("/v1/skills"))
            }
        } finally {
            release.countDown()
            model.clear()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun providersAndModelsReuseOneDocumentWithoutStatusOrRunnerReads() = runTest {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        val model = AdministrationViewModel()
        try {
            ArchiveHttpFixture().use { http ->
                http.reply(
                    "/v1/model-settings",
                    json = """{"revision":7,"accesses":[],"roles":{}}""",
                )
                model.bind(http.client)
                model.enter(null)
                model.open(AdministrationSection.Providers)
                val providers = requireNotNull(model.current)
                await(providers)
                assertNull(providers.error)
                model.open(AdministrationSection.Models)
                assertSame(providers, model.current)
                assertEquals(providers.saved, model.factory)
                assertEquals(1, http.count("/v1/model-settings"))
                assertEquals(0, http.count("/v1/runners"))
                assertEquals(0, http.count("/v1/model-settings/claude-agent"))
                assertEquals(0, http.count("/v1/status"))
            }
        } finally {
            model.clear()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun projectSwitchStartsAtOverviewAndReturningRestoresOnlyThatProjectsDraft() = runTest {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        val model = AdministrationViewModel()
        try {
            ArchiveHttpFixture().use { http ->
                http.reply("/v1/projects/one", json = """{"revision":1,"name":"First"}""")
                http.reply("/v1/projects/two", json = """{"revision":2,"name":"Second"}""")
                model.bind(http.client)
                model.enter(JSONObject("""{"id":"one"}"""))
                model.open(AdministrationSection.General)
                val first = requireNotNull(model.current)
                await(first)
                first.edit("name", JsonPrimitive("Edited first"))
                model.enter(JSONObject("""{"id":"two"}"""))
                assertNull(model.section)
                assertNull(model.current)
                model.open(AdministrationSection.General)
                await(requireNotNull(model.current))
                assertEquals("Second", model.current?.draft?.settingsText("name"))
                model.enter(JSONObject("""{"id":"one"}"""))
                model.open(AdministrationSection.General)
                assertSame(first, model.current)
                assertEquals("Edited first", model.current?.draft?.settingsText("name"))
                assertEquals(1, http.count("/v1/projects/one"))
            }
        } finally {
            model.clear()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun changedCredentialClearsSecretDraftsAndPendingNavigationEvenAtTheSameAddress() = runTest {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        val model = AdministrationViewModel()
        try {
            val first = Api("http://127.0.0.1:12345", "first")
            model.bind(first)
            model.enter(null)
            val document = model.documents.document(first.base, "/settings")
            document.load(read = { json("""{"revision":1}""") })
            document.edit("secret", JsonPrimitive("private"))
            val editor = model.editor
            editor.open("Secret", null, json("""{"key":"private"}"""))
            model.pendingSkillImport = editor
            var navigated = false
            model.navigate { navigated = true }
            assertTrue(model.leaving)
            model.bind(Api(first.base, "second"))
            assertNull(document.draft)
            assertNull(document.saved)
            assertTrue(editor.draft.isEmpty())
            assertNull(editor.title)
            assertNull(model.pendingSkillImport)
            assertFalse(model.active)
            assertFalse(model.leaving)
            model.confirmNavigation()
            assertFalse(navigated)
        } finally {
            model.clear()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun conflictReadsLatestRevisionAndReappliesOnlyEditedFields() = runTest {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        val model = AdministrationViewModel()
        try {
            ArchiveHttpFixture().use { http ->
                val route = "/v1/model-settings"
                http.reply(
                    route,
                    json =
                        """{"revision":1,"accesses":[],"roles":{"reviewer":"old","direct":"old"}}""",
                )
                model.bind(http.client)
                model.enter(null)
                model.open(AdministrationSection.Models)
                val document = requireNotNull(model.current)
                await(document)
                document.edit("roles", json("""{"reviewer":"mine","direct":"old"}"""))
                http.reply(route, 409, """{"message":"Revision conflict"}""")
                http.reply(
                    route,
                    json =
                        """{"revision":2,"accesses":[],"roles":{"reviewer":"remote","direct":"new"}}""",
                )
                model.save()
                await(document)
                assertNotNull(document.incoming)
                assertEquals("1", document.saved?.settingsText("revision"))
                document.reapply()
                assertEquals("2", document.draft?.settingsText("revision"))
                assertEquals(
                    json("""{"reviewer":"mine","direct":"new"}"""),
                    document.draft?.get("roles"),
                )
                val write = http.requests(route).single { it.method == "PUT" }
                assertEquals(
                    1,
                    JSONObject(write.body).getJSONObject("settings").getLong("revision"),
                )
                assertEquals(2, http.requests(route).count { it.method == "GET" })
            }
        } finally {
            model.clear()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun backgroundCompletionInvalidatesItsOwnProjectInsteadOfRefreshingTheVisibleOne() = runTest {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        val model = AdministrationViewModel()
        try {
            ArchiveHttpFixture().use { http ->
                http.reply("/v1/projects/one", json = """{"revision":1,"name":"First"}""")
                http.reply("/v1/projects/two", json = """{"revision":2,"name":"Second"}""")
                model.bind(http.client)
                model.enter(JSONObject("""{"id":"one"}"""))
                model.open(AdministrationSection.General)
                val first = requireNotNull(model.current)
                await(first)
                model.enter(JSONObject("""{"id":"two"}"""))
                model.open(AdministrationSection.General)
                val second = requireNotNull(model.current)
                await(second)
                http.reply("/v1/projects/one", json = """{"revision":3,"name":"Updated first"}""")
                model.refresh(first)
                assertSame(second, model.current)
                assertEquals(1, http.count("/v1/projects/two"))
                assertEquals(1, http.count("/v1/projects/one"))
                model.enter(JSONObject("""{"id":"one"}"""))
                model.open(AdministrationSection.General)
                await(first)
                assertEquals("Updated first", first.draft?.settingsText("name"))
                assertEquals(2, http.count("/v1/projects/one"))
            }
        } finally {
            model.clear()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun languageDraftRequiresExplicitDiscardOrNavigationConfirmation() {
        val model = AdministrationViewModel()
        model.enter(null)
        model.open(AdministrationSection.Language)
        model.editLanguage(AppLanguage.Auto, AppLanguage.German)
        var exited = false
        model.back { exited = true }
        assertTrue(model.discard)
        assertFalse(exited)
        assertEquals(AppLanguage.German, model.languageDraft)
        model.discardAndBack()
        assertNull(model.languageDraft)
        assertNull(model.section)
        model.open(AdministrationSection.Language)
        model.editLanguage(AppLanguage.Auto, AppLanguage.English)
        model.navigate { exited = true }
        assertFalse(exited)
        assertTrue(model.leaving)
        model.confirmNavigation()
        assertTrue(exited)
        assertEquals(AppLanguage.English, model.languageDraft)
    }

    private suspend fun await(document: SettingsDocument) =
        withContext(Dispatchers.IO) { withTimeout(5_000) { while (document.busy) delay(5) } }

    private fun json(value: String) = Json.parseToJsonElement(value) as JsonObject
}
