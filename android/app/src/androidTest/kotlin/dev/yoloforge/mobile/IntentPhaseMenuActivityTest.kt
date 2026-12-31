package dev.yoloforge.mobile

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Rule
import org.junit.Test

/** Exercises the real Activity, native screen tree and touch dispatch without a Factory service. */
class IntentPhaseMenuActivityTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test
    fun draftIntentOpensItsAgentMenuInTheRealConversationScreen() {
        openIntentMenu("draft")
    }

    @Test
    fun queuedRunningAndReviewIntentsOpenTheirAgentMenus() {
        for (status in
            listOf("backlog", "in_progress", "review", "validating", "waiting_acceptance")) {
            openIntentMenu(status)
        }
    }

    private fun openIntentMenu(status: String) {
        compose.runOnUiThread {
            val ticket =
                JSONObject()
                    .put("id", "menu-test")
                    .put("project_id", "project")
                    .put("status", status)
                    .put("draft", status == "draft")
                    .put("prompt", "Menu test")
            compose.activity.installViewFixture(
                JSONObject()
                    .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    .put(
                        "projects",
                        JSONArray().put(JSONObject().put("id", "project").put("name", "Test")),
                    )
                    .put("tickets", JSONArray().put(ticket))
            )
            compose.activity.session(null, ticket, {}, pane = IntentPane.INTENT)
        }
        compose.onNodeWithContentDescription("Ansicht auswählen: Intent").performTouchInput {
            click()
        }
        compose.onNodeWithText("Orchestrator").assertIsDisplayed()
        compose.onNodeWithText("Implementer").assertIsDisplayed()
        compose.onNodeWithText("Review").assertIsDisplayed()
        compose.onNodeWithText("Integrator").assertIsDisplayed()
        compose.onNode(hasText("Intent") and isSelected()).performClick()
        compose.onNodeWithContentDescription("Ansicht auswählen: Intent").assertIsDisplayed()
    }
}
