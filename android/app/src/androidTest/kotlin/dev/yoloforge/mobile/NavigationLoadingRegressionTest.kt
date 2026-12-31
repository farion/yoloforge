package dev.yoloforge.mobile

import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class NavigationLoadingRegressionTest {
    @Test
    fun nativeRowsRenderInListsAndOverviewAndMoveOnRefresh() {
        withActivity { activity ->
            val context =
                JSONObject()
                    .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    .put(
                        "projects",
                        JSONArray().put(JSONObject().put("id", "project").put("name", "Project")),
                    )
            activity.installViewFixture(context)
            activity.projectId = "project"
            val row =
                JSONObject()
                    .put("id", "intent")
                    .put("project_id", "project")
                    .put("revision", 1)
                    .put("status", "backlog")
                    .put("intent_title", "Native intent")
                    .put("has_prompt", true)
                    .put("preview", "Only the preview …")
            fun loaded(row: JSONObject) {
                activity.setView(
                    ApiView(
                        JSONObject().put("snapshot", context).put("rows", JSONArray().put(row)),
                        activity.viewQuery,
                    )
                )
            }
            activity.project()
            activity.cancelNavigationLoad()
            loaded(row)
            activity.project()
            assertSame(row, activity.find("tickets", "intent"))
            assertFalse(
                requireNotNull(activity.intentListShell).rows.getChildAt(0) is ContentSkeleton
            )
            assertEquals("", IntentText.prompt(row))
            assertEquals("Only the preview …", IntentText.preview(row))

            activity.overview()
            activity.cancelNavigationLoad()
            loaded(row)
            activity.overview()
            val initialStage = activity.intentFlow().stage(row)
            assertEquals(
                1,
                (activity.overviewScrolls!![initialStage]!!.getChildAt(0)
                        as android.widget.LinearLayout)
                    .childCount,
            )
            val updated =
                JSONObject(row, row.keys().asSequence().toList().toTypedArray())
                    .put("revision", 2)
                    .put("status", "waiting_acceptance")
            loaded(updated)
            activity.overview()
            val nextStage = activity.intentFlow().stage(updated)
            assertNotEquals(initialStage, nextStage)
            assertEquals(
                0,
                (activity.overviewScrolls!![initialStage]!!.getChildAt(0)
                        as android.widget.LinearLayout)
                    .childCount,
            )
            assertEquals(
                1,
                (activity.overviewScrolls!![nextStage]!!.getChildAt(0)
                        as android.widget.LinearLayout)
                    .childCount,
            )
            assertSame(updated, activity.find("tickets", "intent"))
            assertFalse(row.has("prompt"))
            assertFalse(updated.has("_metadata"))
        }
    }

    @Test
    fun selectedIntentUsesOnlyTheExistingExplicitFullDetailRead() {
        DelayedFactory().use { factory ->
            val row =
                JSONObject()
                    .put("id", "intent")
                    .put("revision", 1)
                    .put("status", "backlog")
                    .put("has_prompt", true)
                    .put("preview", "Only the preview …")
            val response =
                JSONObject()
                    .put(
                        "snapshot",
                        JSONObject()
                            .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY)),
                    )
                    .put("rows", JSONArray().put(row))
            factory.reply("POST " + Api.VIEW_PATH, 200, response.toString())
            factory.reply(
                "GET /v1/tasks/intent",
                200,
                JSONObject()
                    .put("id", "intent")
                    .put("revision", 1)
                    .put("status", "backlog")
                    .put("prompt", "Complete original prompt")
                    .toString(),
            )
            withActivity { activity ->
                val (metadata, detail) =
                    kotlinx.coroutines.runBlocking {
                        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                            val api = Api(factory.endpoint(), "test")
                            val query = JSONObject().put("view", "intent").put("intent", "intent")
                            val metadata = activity.loadSnapshot(api, query, fullIntent = false)
                            assertEquals(0, factory.count("GET /v1/tasks/intent"))
                            metadata to activity.loadSnapshot(api, query)
                        }
                    }
                assertNull(metadata.fullIntent)
                assertEquals("", IntentText.prompt(metadata.flow().find("tickets", "intent")!!))
                assertEquals(
                    "Complete original prompt",
                    IntentText.prompt(detail.flow().find("tickets", "intent")!!),
                )
                assertFalse(detail.rows!!.getJSONObject(0).has("prompt"))
                assertEquals(2, factory.count("POST " + Api.VIEW_PATH))
                assertEquals(1, factory.count("GET /v1/tasks/intent"))
                assertEquals(
                    2,
                    factory.count("GET /v1/desktop/intents/intent/context?complete=true"),
                )
                assertEquals(0, factory.count("GET /v1/desktop/intents/intent/context"))
                assertEquals(1, factory.count("GET /v1/model-settings"))
            }
        }
    }

    @Test
    fun agentMetadataRefreshKeepsThePageHeaderScrollAndPollingGeneration() {
        withActivity { activity ->
            activity.installViewFixture(
                JSONObject().put("projects", JSONArray().put(JSONObject().put("id", "project")))
            )
            activity.projectId = "project"
            activity.online = false
            activity.projectAgents()
            val header = activity.screenHeader
            val page = activity.page
            val generation = activity.generation
            val owner = requireNotNull(activity.agentsPage)
            // Snapshot refresh dispatches showSection; the page owns its own data reads.
            repeat(6) { activity.showSection() }
            assertSame(owner, activity.agentsPage)
            assertSame(header, activity.screenHeader)
            assertSame(page, activity.page)
            assertEquals(generation, activity.generation)
            assertNull(activity.loading)
            activity.projectAgents(force = true)
            assertNotSame(owner, activity.agentsPage)
            assertTrue(activity.generation > generation)
            // While the initial online read is pending, reuse must retain its skeleton.
            activity.online = true
            activity.agentsPage = ProjectAgentsPage("project", true)
            activity.contentLoading("Die Agenten werden gerade geladen.")
            val skeleton = activity.loading
            repeat(6) { activity.showSection() }
            assertSame(skeleton, activity.loading)
            requireNotNull(activity.agentsPage).readFinished()
            activity.showSection()
            assertNull(activity.loading)
            activity.screen("Log")
            assertNull(activity.agentsPage)
        }
    }

    @Test
    fun sectionReadStartsWithItsFinalNavigationIconAndKeepsItUsable() {
        withActivity { activity ->
            activity.installViewFixture(
                JSONObject()
                    .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    .put(
                        "projects",
                        JSONArray().put(JSONObject().put("id", "project").put("name", "Project")),
                    )
            )
            activity.projectId = "project"
            for ((view, section) in
                listOf(
                    "tasks" to Section.INTENTS,
                    "sessions" to Section.SESSIONS,
                    "overview" to Section.OVERVIEW,
                    "infrastructure" to Section.INFRASTRUCTURE,
                )) {
                activity.section = section
                assertFalse(activity.scopedView(view, "", "directs", false, "active", {}))
                assertNull(activity.screenHeader.back)
                val navigation = activity.screenHeader.navigation as NavigationActionView
                assertEquals(R.drawable.ic_menu, navigation.icon)
                assertNull(navigation.loadingReason)
                assertNotNull(activity.loading)
                activity.cancelNavigationLoad()
            }
        }
    }

    @Test
    fun newlyCreatedChatWithoutCommandOpensWithoutCrashing() {
        withActivity { activity ->
            val direct =
                JSONObject().put("id", "new-chat").put("project_id", "project").put("state", "open")
            activity.installViewFixture(
                JSONObject()
                    .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    .put("directs", JSONArray().put(direct)),
                JSONObject().put("direct", "new-chat"),
            )
            activity.online = false
            activity.intentStateIncompatible = false
            activity.directSession(direct)
            assertNotNull(activity.liveConversation)
            val live = requireNotNull(activity.liveConversation)
            assertNull(live.run)
            assertTrue(activity.pageBody is ConversationViewport)
            activity.vault.put(
                "credentials",
                JSONObject().put("base", "http://127.0.0.1:1").put("token", "test"),
            )
            activity.renderDirectOptions(
                live,
                "/v1/directs/new-chat/prompt",
                listOf(JSONObject().put("id", "runner").put("name", "Runner")),
                "",
                DirectOptions(),
            )
            assertNotNull(live.editor)
            assertNotNull(live.initialOptionsView)
        }
    }

    @Test
    fun chatFilterReadAndResponseKeepTheSameHeaderAndTabs() {
        withActivity { activity ->
            activity.installViewFixture(
                JSONObject()
                    .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    .put(
                        "projects",
                        JSONArray().put(JSONObject().put("id", "project").put("name", "Project")),
                    )
            )
            activity.projectId = "project"
            activity.sessionList()
            activity.cancelNavigationLoad()
            val header = activity.screenHeader
            val shell = requireNotNull(activity.chatListShell)
            val filters = shell.filters
            val generation = activity.generation
            loaded(activity)
            activity.sessionList()
            activity.sessionArchive = true
            activity.sessionList()
            activity.cancelNavigationLoad()
            assertSame(header, activity.screenHeader)
            assertSame(shell, activity.chatListShell)
            assertSame(filters, activity.chatListShell!!.filters)
            assertEquals(generation, activity.generation)
            assertNull(activity.loading)
            assertTrue(shell.rows.getChildAt(0) is ContentSkeleton)
            loaded(activity)
            activity.sessionList()
            assertSame(header, activity.screenHeader)
            assertSame(filters, requireNotNull(activity.chatListShell).filters)
            assertFalse(shell.rows.getChildAt(0) is ContentSkeleton)
            activity.selectProject("project")
            assertTrue(activity.sessionArchive)
            activity.selectProject("another-project")
            assertNull(activity.chatListShell)
            assertFalse(activity.sessionArchive)
        }
    }

    @Test
    fun chatWithoutProjectReplacesItsLoadingRowsInsteadOfAppendingMessages() {
        withActivity { activity ->
            activity.installViewFixture(
                JSONObject()
                    .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    .put("projects", JSONArray().put(JSONObject().put("id", "project")))
            )
            activity.projectId = null
            activity.sessionList()
            activity.cancelNavigationLoad()
            loaded(activity)
            repeat(2) { activity.sessionList() }
            assertEquals(1, activity.page.childCount)
            assertEquals(1, requireNotNull(activity.chatListShell).rows.childCount)
        }
    }

    @Test
    fun intentTabsSearchAndPaginationKeepTheSamePageWhileOnlyRowsReload() {
        withActivity { activity ->
            activity.installViewFixture(
                JSONObject()
                    .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    .put(
                        "projects",
                        JSONArray().put(JSONObject().put("id", "project").put("name", "Project")),
                    )
            )
            activity.projectId = "project"
            activity.project()
            activity.cancelNavigationLoad()
            val header = activity.screenHeader
            val page = activity.page
            val shell = requireNotNull(activity.intentListShell)
            val filters = shell.filters
            val generation = activity.generation
            for ((bucket, query) in listOf(1 to "", 2 to "", 0 to "Suchtext")) {
                activity.intentBucket = bucket
                activity.intentQuery = query
                activity.project()
                activity.cancelNavigationLoad()
                assertSame(header, activity.screenHeader)
                assertSame(page, activity.page)
                assertSame(shell, activity.intentListShell)
                assertSame(filters, shell.filters)
                assertEquals(generation, activity.generation)
                assertNull(activity.loading)
                assertTrue(shell.rows.getChildAt(0) is ContentSkeleton)
                assertEquals(query, activity.viewQuery.getString("q"))
                assertEquals(
                    listOf("active", "draft", "archive")[bucket],
                    activity.viewQuery.getString("bucket"),
                )
                loaded(activity, JSONObject().put("sort_key", 42).put("id", "next"))
                repeat(2) { activity.project() }
                assertSame(shell, activity.intentListShell)
                assertSame(filters, shell.filters)
                assertFalse(shell.rows.getChildAt(0) is ContentSkeleton)
                assertEquals(1, page.childCount)
                assertEquals(
                    2,
                    shell.rows.childCount,
                ) // Empty message and pagination, never accumulated.
            }
            activity.viewQuery.put("before_id", "next").put("before_key", 42)
            activity.project()
            activity.cancelNavigationLoad()
            assertSame(shell, activity.intentListShell)
            assertSame(header, activity.screenHeader)
            assertEquals("next", activity.viewQuery.getString("before_id"))
            assertTrue(shell.rows.getChildAt(0) is ContentSkeleton)
            activity.selectProject("project")
            assertEquals("Suchtext", activity.intentQuery)
            assertEquals("next", activity.viewQuery.getString("before_id"))
            activity.intentBucket = 2
            activity.selectProject("another-project")
            assertNull(activity.intentListShell)
            assertEquals("", activity.intentQuery)
            assertEquals(0, activity.intentBucket)
            assertFalse(activity.viewQuery.has("before_id"))
            activity.project()
            activity.cancelNavigationLoad()
            assertEquals("", activity.viewQuery.getString("q"))
            assertEquals("active", activity.viewQuery.getString("bucket"))
            assertFalse(activity.viewQuery.has("before_key"))
            assertNotSame(shell, activity.intentListShell)
            activity.screen("Log")
            assertNull(activity.intentListShell)
        }
    }

    private fun loaded(activity: MainActivity, next: JSONObject? = null) {
        activity.setView(
            ApiView(
                JSONObject()
                    .put("snapshot", activity.snapshot)
                    .put("rows", JSONArray())
                    .put("next", next),
                activity.viewQuery,
            )
        )
    }

    private fun withActivity(test: (MainActivity) -> Unit) {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val vault = Vault(context)
        val previous = vault.get("credentials")
        try {
            vault.put("credentials", null)
            ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                scenario.onActivity { activity -> test(activity) }
            }
        } finally {
            vault.put("credentials", previous)
        }
    }
}
