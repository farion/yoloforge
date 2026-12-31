package dev.yoloforge.mobile

import android.content.ClipData
import android.content.ClipboardManager
import android.net.Uri
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.remember
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextRange
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ComposerClipboardComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun imageClipboardUsesAttachmentHandlerAndPlainTextUsesNormalPaste() {
        val text = "Eigene Antwort"
        val field = TextFieldState(text, TextRange(text.length))
        val received = mutableListOf<Uri>()
        val uri = Uri.parse("content://test/answer.png")
        val clipboard =
            InstrumentationRegistry.getInstrumentation()
                .targetContext
                .getSystemService(ClipboardManager::class.java)
        compose.setContent {
            YoloTheme {
                ComposerBody(
                    AndroidComposerPlatform,
                    field,
                    ComposerUiState(answering = true),
                    remember { FocusRequester() },
                    0,
                    {},
                    { fail("Paste submitted an answer") },
                    received::add,
                    {},
                    {},
                )
            }
        }
        val input = compose.onNodeWithContentDescription("OpenCode-Prompt")
        input.performClick()
        compose.runOnIdle {
            clipboard.setPrimaryClip(ClipData("answer", arrayOf("image/png"), ClipData.Item(uri)))
        }
        input.performSemanticsAction(SemanticsActions.PasteText) { it() }
        compose.runOnIdle {
            assertEquals(listOf(uri), received)
            assertEquals(text, field.text.toString())
            field.edit { selection = TextRange(length) }
            clipboard.setPrimaryClip(ClipData.newPlainText("text", " plus Text"))
        }
        input.performSemanticsAction(SemanticsActions.PasteText) { it() }
        compose.runOnIdle {
            assertEquals("$text plus Text", field.text.toString())
            assertEquals(1, received.size)
        }
    }
}
