package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SessionNavigationRenderTest {
    @get:Rule val compose = createComposeRule()

    private fun roster() =
        SessionFamilyNavigation()
            .merge(
                "root",
                JSONObject(
                    """{
        "main_session_id":"main","count":2,"working":1,"entries":[
          {"session_id":"one","title":"First task","status":"working","complete":true},
          {"session_id":"two","title":"Second task","status":"succeeded","complete":true}
        ],"shells":[{"id":"sh_one","session_id":"two","command":"long command","status":"running"}]}"""
                ),
            )

    @Test
    fun buttonsSitBelowThePromptWithSpacingAndMenuSwitchesInTheMainArea() {
        var state by mutableStateOf(roster())
        var shell = ""
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(360.dp)) {
                    Text(
                        state.selectedChild?.title ?: "Main history",
                        Modifier.testTag("main-area"),
                    )
                    Text("Unsent draft", Modifier.fillMaxWidth().testTag("promptbox"))
                    SessionNavigationContent(
                        state,
                        { state = state.copy(selected = it) },
                        { shell = it },
                        {},
                    )
                }
            }
        }
        val prompt = compose.onNodeWithTag("promptbox").fetchSemanticsNode().boundsInRoot
        val agents =
            compose.onNodeWithTag("session-navigation-agents").fetchSemanticsNode().boundsInRoot
        val shells =
            compose.onNodeWithTag("session-navigation-shells").fetchSemanticsNode().boundsInRoot
        assertTrue(agents.top >= prompt.bottom)
        assertTrue(shells.left - agents.right >= with(compose.density) { 12.dp.toPx() } - 1f)
        compose.onNodeWithTag("session-navigation-agents").performClick()
        compose.onNodeWithText("Second task · Abgeschlossen").performClick()
        compose.onNodeWithTag("main-area").assertTextEquals("Second task")
        compose.onNodeWithTag("session-navigation-shells").performClick()
        compose.onNodeWithText("Second task · long command").performClick()
        assertEquals("sh_one", shell)
        assertEquals("two", state.selected)
        compose.onNodeWithTag("session-navigation-agents").performClick()
        compose.onNodeWithText("Hauptsession").performClick()
        compose.onNodeWithTag("main-area").assertTextEquals("Main history")
        compose.onNodeWithText("Unsent draft").assertExists()
    }

    @Test
    fun waitingChildIsPurpleAndNotCountedAsWorkingWhileCompletedChildrenRemainSelectable() {
        val page =
            JSONObject(
                """{"main_session_id":"main","count":2,"working":0,"entries":[
            {"session_id":"one","title":"First task","status":"needs_input","complete":true},
            {"session_id":"two","title":"Second task","status":"succeeded","complete":true}]}"""
            )
        val state = SessionFamilyNavigation().merge("root", page)
        compose.setContent { YoloTheme { SessionNavigationContent(state, {}, {}, {}) } }
        compose.onNodeWithText("0/2").assertExists()
        compose.onNodeWithTag("session-navigation-agents").performClick()
        compose.onNodeWithText("First task · Antwort benötigt").assertExists()
        compose.onNodeWithText("Second task · Abgeschlossen").assertExists()
        assertEquals(FactoryStyle.PURPLE, nativeChildStatus("needs_input").second)
    }

    @Test
    fun nativeQuestionUnlocksTheActualComposerWithoutLosingTheMainPromptDraft() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        lateinit var editor: SessionEditor
        compose.runOnUiThread {
            editor =
                SessionEditor(
                    context,
                    "Main draft",
                    "draft",
                    "/main",
                    "/main",
                    ArrayList(),
                    ArrayList(),
                    SessionEditor.DraftWriter { _, _, _, _ -> },
                    {},
                    { _, _ -> },
                    { _, _ -> },
                    { false },
                )
            editor.navigation(roster().copy(selected = "one"), {}, {}, {})
            editor.action("Senden", null, false)
        }
        compose.setContent { AndroidView(factory = { editor.container }) }
        val agents =
            compose.onNodeWithTag("session-navigation-agents").fetchSemanticsNode().boundsInRoot
        val shells =
            compose.onNodeWithTag("session-navigation-shells").fetchSemanticsNode().boundsInRoot
        val attachments =
            compose
                .onNodeWithContentDescription("Bilder und Dateien hinzufügen")
                .fetchSemanticsNode()
                .boundsInRoot
        assertTrue(agents.right <= shells.left)
        assertTrue(shells.right <= attachments.left)
        assertTrue(kotlin.math.abs(shells.center.y - attachments.center.y) < 1f)
        compose.onNodeWithContentDescription("OpenCode-Prompt").assertIsNotEnabled()
        compose.runOnUiThread { editor.answerMode("Native answer", true, {}, {}) }
        compose.onNodeWithContentDescription("OpenCode-Prompt").assertIsEnabled()
        compose.runOnUiThread {
            editor.leaveAnswerMode()
            editor.navigation(roster(), {}, {}, {})
            editor.action("Senden", null, false)
        }
        compose.onNodeWithContentDescription("OpenCode-Prompt").assertIsEnabled()
        assertEquals("Main draft", editor.normalText())
    }

    @Test
    fun closingTheShellDialogDoesNotMutateTheProcessAndOlderRepliesCannotUndoItsExit() {
        compose.setContent { YoloTheme { Text("Main history") } }
        val original =
            JSONObject(
                """{"id":"sh_one","command":"long command","status":"running",
            "output":"available output","revision":1,"observed_unix_ms":1}"""
            )
        val originalText = original.toString()
        lateinit var dialog: NativeShellDialog
        lateinit var activity: androidx.activity.ComponentActivity
        compose.runOnUiThread {
            activity =
                org.robolectric.Robolectric.buildActivity(
                        androidx.activity.ComponentActivity::class.java
                    )
                    .setup()
                    .get()
            dialog = NativeShellDialog(activity, original)
            dialog.show()
            dialog.refresh(JSONObject(originalText).put("status", "exited").put("revision", 2))
            dialog.refresh(JSONObject(originalText).put("revision", 1))
        }
        compose.onNodeWithText("Status: exited").assertExists()
        compose.onNodeWithText("Status: running").assertDoesNotExist()
        compose.onNodeWithContentDescription("Shell schließen").performClick()
        compose.runOnIdle { assertFalse(dialog.isShowing) }
        assertEquals(originalText, original.toString())
        compose.runOnUiThread { activity.finish() }
    }
}
