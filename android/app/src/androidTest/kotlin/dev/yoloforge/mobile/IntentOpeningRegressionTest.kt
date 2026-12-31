package dev.yoloforge.mobile

import android.view.View
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentOpeningRegressionTest {
    @Test
    fun completedIntentOpensItsUnifiedConversation() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.vault.put(
                    "credentials",
                    JSONObject().put("base", "https://factory.example").put("token", "test"),
                )
                val intent =
                    JSONObject()
                        .put("id", "intent")
                        .put("project_id", "project")
                        .put("status", "target_main_confirmed")
                        .put("execution_command", "merge")
                        .put("intent_title", "Abwärtskompatibilität mit Brückenversion entfernen")
                val command =
                    JSONObject()
                        .put("id", "merge")
                        .put("kind", "run_agent")
                        .put("state", "succeeded")
                        .put("agent_spec", JSONObject().put("role", "merger"))
                val snapshot =
                    JSONObject()
                        .put("server_capabilities", JSONArray().put("intent-history-input-v1"))
                        .put("commands", JSONArray().put(command))
                        .put(
                            "projects",
                            JSONArray()
                                .put(JSONObject().put("id", "project").put("name", "Project")),
                        )
                activity.setView(
                    ApiView(
                        JSONObject().put("snapshot", snapshot).put("rows", JSONArray().put(intent)),
                        JSONObject().put("view", "intents"),
                    )
                )
                activity.online = false
                activity.foreground = false
                activity.session(command, intent, null)
                val conversation = requireNotNull(activity.liveConversation)
                assertNotNull(conversation.unifiedHistory)
                assertNotNull(conversation.editor)
                assertEquals("intent", conversation.ticket?.optString("id"))
                val history = requireNotNull(conversation.unifiedHistory)
                history.commands["merge"] = command
                history.detailsLoaded = true
                history.inputsLoaded = true
                history.eventsLoaded = true
                history.details =
                    IntentHistoryDetails(
                        JSONObject(intent.toString())
                            .put("description", "## Auftrag\nKompatibilität entfernen."),
                        JSONObject(),
                        null,
                    )
                history.page =
                    ConversationHistory.Page(
                        (0 until 50).map { index ->
                            ConversationHistory.Message(
                                "merge",
                                JSONObject()
                                    .put("id", "message/$index")
                                    .put("type", "assistant")
                                    .put("text", "Schritt $index: Umsetzung **abgeschlossen**."),
                                index.toLong(),
                                index.toLong(),
                            )
                        },
                        false,
                        false,
                    )
                conversation.renderUnifiedHistory(null)
                conversation.updateUnifiedHistory(activity.intentFlow(), command, intent)
                conversation.viewport.showPreparedHistory()
                conversation.viewport.measure(
                    View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(1600, View.MeasureSpec.EXACTLY),
                )
                conversation.viewport.layout(0, 0, 1080, 1600)
                conversation.viewport.viewTreeObserver.dispatchOnPreDraw()
                activity.vault.put("credentials", null)
            }
            InstrumentationRegistry.getInstrumentation().waitForIdleSync()
            scenario.onActivity { activity ->
                val conversation = requireNotNull(activity.liveConversation)
                assertTrue(conversation.scroll.endOffset() > 0)
                assertEquals(View.VISIBLE, conversation.scroll.visibility)
            }
        }
    }
}
