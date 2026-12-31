package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class IntentOverflowComposeTest {
    @get:Rule val compose = createEmptyComposeRule()

    @Test
    fun offlineIntentHeaderOpensItsActionsFromANativeViewHierarchy() = withActivity { scenario ->
        showHeader(scenario, IntentState.Backlog, false)
        compose.onNodeWithContentDescription("Weitere Intent-Aktionen").performClick()
        compose.onNodeWithText("Intent löschen").assertIsNotEnabled()
        compose.onNodeWithText(IntentAction.Implement.label + " …").assertIsNotEnabled()
    }

    @Test
    fun onlineIntentMenusOpenInEveryNonDraftState() = withActivity { scenario ->
        for (state in IntentState.entries.filter { it != IntentState.Draft }) {
            showHeader(scenario, state, true)
            compose.onNodeWithContentDescription("Weitere Intent-Aktionen").performClick()
            compose.onNodeWithText("Intent löschen").assertExists()
        }
    }

    @Test
    fun draftHeaderKeepsEditingDeletingAndStatisticsInsideTheMenu() = withActivity { scenario ->
        showHeader(scenario, IntentState.Draft, true)
        compose.onNodeWithContentDescription("Entwurf bearbeiten").assertDoesNotExist()
        compose.onNodeWithContentDescription("Intent löschen").assertDoesNotExist()
        compose.onNodeWithContentDescription("Statistik").assertDoesNotExist()
        compose.onNodeWithContentDescription("Weitere Intent-Aktionen").performClick()
        compose.onNodeWithText("Entwurf bearbeiten").assertIsEnabled()
        compose.onNodeWithText("Intent löschen").assertIsEnabled()
        compose.onNodeWithText("Statistik").assertIsEnabled()
    }

    @Test
    fun offlineDraftMenuPreservesTheDeletionAndStatisticsBlockers() = withActivity { scenario ->
        showHeader(scenario, IntentState.Draft, false)
        compose.onNodeWithContentDescription("Weitere Intent-Aktionen").performClick()
        compose.onNodeWithText("Intent löschen").assertIsNotEnabled()
        compose.onNodeWithText("Statistik").assertIsNotEnabled()
    }

    @Test
    fun intentPaneOpensTheConversationOverflowWithoutAChat() = withActivity { scenario ->
        scenario.onActivity { activity ->
            activity.online = false
            activity.installViewFixture(
                JSONObject().put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
            )
            activity.conversationScreen("OpenCode", null, null)
            val live = ActivityConversation(activity, "", null, null, LinearLayout(activity), false)
            live.ticket = JSONObject().put("id", "intent").put("status", "backlog")
            live.intentPane = IntentPane.INTENT
            live.unifiedHistory = IntentHistoryState()
            activity.bindSessionMenu(activity.surface.getChildAt(0) as LinearLayout, live)
        }
        compose.onNodeWithContentDescription("Statistik").assertDoesNotExist()
        compose.onNodeWithContentDescription("OpenCode-Aktionen").performClick()
        compose.onNodeWithText("Statistik").assertIsNotEnabled()
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        compose.onNodeWithText(context.getString(R.string.intent_jump_section)).assertIsEnabled()
        compose.onNodeWithText("Intent löschen").assertIsNotEnabled()
    }

    @Test
    fun fullIntentDetailsOpenReviewActionsForACompletedImplementation() = withActivity { scenario ->
        scenario.onActivity { activity ->
            val ticket = completedImplementation(activity)
            activity.intentDetails(ticket)
        }
        compose.onNodeWithContentDescription("Weitere Intent-Aktionen").performClick()
        compose.onNodeWithText(IntentAction.Validate.label + " …").assertIsEnabled()
        compose.onNodeWithText(IntentAction.Merge.label + " …").assertIsEnabled()
    }

    @Test
    fun intentPaneOpensReviewActionsWithItsImplementationRun() = withActivity { scenario ->
        scenario.onActivity { activity ->
            val ticket = completedImplementation(activity)
            activity.conversationScreen("OpenCode", null, null)
            val live =
                ActivityConversation(
                    activity,
                    "implementation",
                    null,
                    null,
                    LinearLayout(activity),
                    false,
                )
            live.ticket = ticket
            live.run = activity.snapshot!!.getJSONArray("commands").getJSONObject(0)
            live.intentPane = IntentPane.INTENT
            activity.bindSessionMenu(activity.surface.getChildAt(0) as LinearLayout, live)
        }
        compose.onNodeWithContentDescription("OpenCode-Aktionen").performClick()
        compose.onNodeWithText(IntentAction.Validate.label + " …").assertIsEnabled()
        compose.onNodeWithText(IntentAction.Merge.label + " …").assertIsEnabled()
    }

    @Test
    fun acceptanceIsAvailableInTheConversationMenuInsteadOfTheHeader() = withActivity { scenario ->
        scenario.onActivity { activity ->
            val ticket = completedImplementation(activity).put("status", "waiting_acceptance")
            activity.conversationScreen("OpenCode", null, null)
            val live = ActivityConversation(activity, "", null, null, LinearLayout(activity), false)
            live.ticket = ticket
            activity.bindSessionMenu(activity.surface.getChildAt(0) as LinearLayout, live)
        }
        compose.onNodeWithContentDescription(IntentAction.Accept.label).assertDoesNotExist()
        compose.onNodeWithContentDescription("OpenCode-Aktionen").performClick()
        compose.onNodeWithText(IntentAction.Accept.label).assertIsEnabled()
    }

    private fun completedImplementation(activity: MainActivity): JSONObject {
        val ticket =
            JSONObject()
                .put("id", "intent")
                .put("project_id", "project")
                .put("status", "validating")
                .put("title", "Review")
                .put("prompt", "Test")
                .put("execution_command", "implementation")
                .put("revision", 1)
        val command =
            JSONObject()
                .put("id", "implementation")
                .put("stream_id", "stream")
                .put("kind", "run_agent")
                .put("state", "succeeded")
                .put("runner_id", "runner")
                .put("agent_spec", JSONObject().put("role", ""))
                .put(
                    "workspace_spec",
                    JSONObject()
                        .put("setup", JSONObject().put("repository_source", "factory:managed")),
                )
                .put(
                    "result",
                    JSONObject()
                        .put(
                            "agent",
                            JSONObject()
                                .put("phase", "succeeded")
                                .put(
                                    "summary",
                                    "[yoloforge:publication-prepared]\nImplementation ready",
                                ),
                        ),
                )
        activity.online = true
        activity.projectId = "project"
        val snapshot =
            JSONObject()
                .put(
                    "server_capabilities",
                    JSONArray()
                        .put(IntentState.CAPABILITY)
                        .put("intent-actions-v1")
                        .put("delete-intent-v2")
                        .put("session-options-v1"),
                )
                .put(
                    "projects",
                    JSONArray().put(JSONObject().put("id", "project").put("name", "Project")),
                )
                .put("tickets", JSONArray().put(ticket))
                .put("commands", JSONArray().put(command))
                .put(
                    "streams",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("id", "stream")
                                .put("project_id", "project")
                                .put("ticket_ids", JSONArray().put("intent"))
                        ),
                )
        activity.setView(
            ApiView(
                    JSONObject().put("snapshot", snapshot).put("rows", JSONArray().put(ticket)),
                    activity.intentSessionQuery("intent", null),
                )
                .also { it.fullIntent = ticket }
        )
        return ticket
    }

    private fun showHeader(
        scenario: ActivityScenario<MainActivity>,
        state: IntentState,
        online: Boolean,
    ) {
        scenario.onActivity { activity ->
            activity.online = online
            val snapshot =
                JSONObject()
                    .put(
                        "server_capabilities",
                        JSONArray()
                            .put(IntentState.CAPABILITY)
                            .put("intent-actions-v1")
                            .put("delete-intent-v2"),
                    )
            activity.installViewFixture(snapshot)
            val ticket = JSONObject().put("id", "intent").put("status", state.code)
            val header = LinearLayout(activity)
            activity.setContentView(header)
            activity.intentDetailActions(header, IntentFlow(snapshot), ticket, null, null)
            assertEquals(
                "Only the overflow button belongs in the Intent action header",
                1,
                header.childCount,
            )
        }
    }

    private fun withActivity(test: (ActivityScenario<MainActivity>) -> Unit) {
        val vault = Vault(InstrumentationRegistry.getInstrumentation().targetContext)
        val credentials = vault.get("credentials")
        try {
            vault.put("credentials", null)
            ActivityScenario.launch(MainActivity::class.java).use { scenario -> test(scenario) }
        } finally {
            vault.put("credentials", credentials)
        }
    }
}
