package dev.yoloforge.mobile

import android.content.ClipData
import android.content.ClipboardManager
import android.net.Uri
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Native paste against the real SessionEditor; no file reads or transport. */
class IntentHistoryClipboardTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun phaseChangesKeepTheSameAttachmentTargetAndRespectSubmissionLocks() {
        lateinit var editor: SessionEditor
        val received = mutableListOf<String>()
        compose.setContent {
            val context = LocalContext.current
            editor = remember {
                SessionEditor(
                        context,
                        "Persistent draft",
                        "intent-key",
                        "/v1/tasks/intent/inputs",
                        "/v1/tasks/intent/inputs",
                        mutableListOf(),
                        mutableListOf(),
                        SessionEditor.DraftWriter { _, _, _, _ -> },
                        { fail("Paste opened the file picker") },
                        { target, uri ->
                            assertEquals("intent-key", target.key)
                            target.images.add(JSONObject().put("name", uri.toString()))
                            received.add(uri.toString())
                            target.update()
                        },
                        { _, _ -> fail("Paste opened a preview") },
                        { true },
                    )
                    .apply {
                        intentSession = true
                        intentMode = IntentHistoryPolicy.Mode.SUPPLEMENT
                        action("Ergänzen", null, false)
                    }
            }
            AndroidView(factory = { editor.container })
        }
        val input = compose.onNodeWithContentDescription("OpenCode-Prompt")
        val clipboard =
            InstrumentationRegistry.getInstrumentation()
                .targetContext
                .getSystemService(ClipboardManager::class.java)
        input.performClick()
        fun paste(name: String) {
            compose.runOnIdle {
                clipboard.setPrimaryClip(
                    ClipData(
                        "image",
                        arrayOf("image/png"),
                        ClipData.Item(Uri.parse("content://test/$name.png")),
                    )
                )
            }
            input.performSemanticsAction(SemanticsActions.PasteText) { it() }
        }
        paste("first")
        compose.runOnIdle {
            assertEquals(1, editor.images.size)
            editor.intentMode = IntentHistoryPolicy.Mode.LOCKED
            editor.action("Senden", "Review running", false)
            assertFalse(editor.canAttach())
        }
        paste("locked")
        compose.runOnIdle {
            assertEquals(1, received.size)
            editor.path = "/v1/tasks/intent/implementation-prompt"
            editor.intentMode = IntentHistoryPolicy.Mode.REWORK
            editor.action("Nacharbeit anfordern", null, false)
        }
        paste("second")
        compose.runOnIdle {
            assertEquals(2, editor.images.size)
            assertEquals("Persistent draft", editor.text())
            assertEquals("intent-key", editor.key)
        }
    }
}
