package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.text.TextRange
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

@OptIn(androidx.compose.ui.test.ExperimentalTestApi::class)
class ComposerComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun placeholderAndSingleLineTextAreVerticallyCenteredAndMultilineStillGrows() {
        val text = ComposerTextState("")
        compose.setContent {
            YoloTheme {
                ComposerBody(
                    AndroidComposerPlatform,
                    text.field,
                    ComposerUiState(),
                    remember { FocusRequester() },
                    0,
                    {},
                    {},
                    {},
                    {},
                    {},
                )
            }
        }
        fun centeredHeight(): Float {
            val field =
                compose
                    .onNodeWithTag("prompt-field", useUnmergedTree = true)
                    .fetchSemanticsNode()
                    .boundsInRoot
            val content =
                compose
                    .onNodeWithTag("prompt-content", useUnmergedTree = true)
                    .fetchSemanticsNode()
                    .boundsInRoot
            assertEquals(field.center.y, content.center.y, 1f)
            return field.height
        }
        val initialHeight = centeredHeight()
        compose.onNodeWithContentDescription("OpenCode-Prompt").performTextReplacement("Eine Zeile")
        assertEquals(initialHeight, centeredHeight(), 1f)
        compose
            .onNodeWithContentDescription("OpenCode-Prompt")
            .performTextReplacement("Erste\nZweite\nDritte")
        assertTrue(centeredHeight() > initialHeight)
    }

    @Test
    fun blockedSplitSendDisablesBothSendAndDeliveryMenu() {
        compose.setContent {
            YoloTheme {
                ComposerActions(
                    AndroidComposerPlatform,
                    ComposerUiState(blocked = "Offline", deliveryMenu = true),
                    { fail("Blocked prompt was sent") },
                    {},
                )
            }
        }
        compose.onNodeWithContentDescription("Prompt senden").assertIsNotEnabled()
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        compose
            .onNodeWithContentDescription(context.getString(R.string.prompt_delivery_action))
            .assertIsNotEnabled()
    }

    @Test
    fun composerFocusOwnershipFollowsTheFocusedField() {
        var focused = false
        val first = ComposerTextState("chat")
        val other = ComposerTextState("other")
        compose.setContent {
            YoloTheme {
                Column {
                    ComposerBody(
                        AndroidComposerPlatform,
                        first.field,
                        ComposerUiState(),
                        remember { FocusRequester() },
                        0,
                        {},
                        {},
                        {},
                        {},
                        {},
                        focusChanged = { focused = it },
                    )
                    ComposerBody(
                        AndroidComposerPlatform,
                        other.field,
                        ComposerUiState(),
                        remember { FocusRequester() },
                        0,
                        {},
                        {},
                        {},
                        {},
                        {},
                        description = "Other field",
                    )
                }
            }
        }
        compose.onNodeWithContentDescription("OpenCode-Prompt").performClick()
        compose.runOnIdle { assertTrue(focused) }
        compose.onNodeWithContentDescription("Other field").performClick()
        compose.runOnIdle {
            assertFalse(focused)
            assertEquals("chat", first.text())
        }
    }

    @Test
    fun editingAndRecompositionNeverSubmitAndHardwareEnterSendsOnce() {
        val text = ComposerTextState("draft")
        val state = mutableStateOf(ComposerUiState())
        val sent = mutableListOf<String>()
        val edits = mutableListOf<String>()
        compose.setContent {
            YoloTheme {
                Column {
                    ComposerBody(
                        AndroidComposerPlatform,
                        text.field,
                        state.value,
                        remember { FocusRequester() },
                        0,
                        { if (text.observe(it)) edits.add(it) },
                        { sent.add(it) },
                        {},
                        {},
                        {},
                    )
                    ComposerActions(AndroidComposerPlatform, state.value, { sent.add(it) }, {})
                }
            }
        }
        val input = compose.onNodeWithContentDescription("OpenCode-Prompt")
        input.performTextReplacement("edited draft")
        compose.runOnIdle {
            state.value = state.value.copy(actionDescription = "Prompt senden")
            assertTrue(sent.isEmpty())
        }
        input.performKeyInput { pressKey(Key.Enter) }
        compose.runOnIdle {
            assertEquals(listOf("queue"), sent)
            assertEquals(listOf("edited draft"), edits)
        }
        input.performKeyInput {
            keyDown(Key.ShiftLeft)
            pressKey(Key.Enter)
            keyUp(Key.ShiftLeft)
        }
        compose.runOnIdle {
            assertEquals(1, sent.size)
            assertEquals("edited draft\n", text.text())
            assertEquals(TextRange("edited draft\n".length), text.field.selection)
        }
    }

    @Test
    fun shiftEnterReplacesAReversedSelectionInAnAnswerAndMovesTheCursorAfterTheNewline() {
        val text = ComposerTextState("left selected right")
        val sent = mutableListOf<String>()
        compose.setContent {
            YoloTheme {
                ComposerBody(
                    AndroidComposerPlatform,
                    text.field,
                    ComposerUiState(answering = true),
                    remember { FocusRequester() },
                    0,
                    {},
                    { sent.add(it) },
                    {},
                    {},
                    {},
                )
            }
        }
        val input = compose.onNodeWithContentDescription("OpenCode-Prompt")
        input.performClick()
        compose.runOnIdle { text.field.edit { selection = TextRange(13, 5) } }
        input.performKeyInput {
            keyDown(Key.ShiftLeft)
            pressKey(Key.Enter)
            keyUp(Key.ShiftLeft)
        }
        compose.runOnIdle {
            assertEquals("left \n right", text.text())
            assertEquals(TextRange(6), text.field.selection)
            assertTrue(sent.isEmpty())
        }
    }

    @Test
    fun multilineFormHandlesShiftEnterWithoutChangingNormalEnterOrSubmitting() {
        val text = ComposerTextState("")
        val sent = mutableListOf<String>()
        compose.setContent {
            YoloTheme {
                ComposerBody(
                    AndroidComposerPlatform,
                    text.field,
                    ComposerUiState(),
                    remember { FocusRequester() },
                    0,
                    {},
                    { sent.add(it) },
                    {},
                    {},
                    {},
                    submitOnEnter = false,
                )
            }
        }
        val input = compose.onNodeWithContentDescription("OpenCode-Prompt")
        input.performTextReplacement("draft")
        input.performKeyInput {
            keyDown(Key.ShiftLeft)
            pressKey(Key.Enter)
            keyUp(Key.ShiftLeft)
        }
        compose.runOnIdle {
            assertEquals("draft\n", text.text())
            assertTrue(sent.isEmpty())
        }
        input.performKeyInput { pressKey(Key.Enter) }
        compose.runOnIdle {
            assertEquals("draft\n\n", text.text())
            assertTrue(sent.isEmpty())
        }
    }

    @Test
    fun blockerDisablesInputSendAndAttachmentAndExposesTheConcreteReason() {
        val text = ComposerTextState("retained")
        compose.setContent {
            YoloTheme {
                val state =
                    ComposerUiState(
                        editable = false,
                        blocked = "Keine Verbindung zur Factory.",
                        attachBlocked = "Keine Verbindung zur Factory.",
                    )
                Column {
                    ComposerBody(
                        AndroidComposerPlatform,
                        text.field,
                        state,
                        remember { FocusRequester() },
                        0,
                        {},
                        { fail("Unexpected send") },
                        {},
                        {},
                        {},
                    )
                    ComposerActions(
                        AndroidComposerPlatform,
                        state,
                        { fail("Unexpected send") },
                        { fail("Unexpected attachment picker") },
                    )
                }
            }
        }
        val reason =
            SemanticsMatcher.expectValue(
                SemanticsProperties.StateDescription,
                "Keine Verbindung zur Factory.",
            )
        for (label in listOf("OpenCode-Prompt", "Prompt senden", "Bilder und Dateien hinzufügen")) {
            compose.onNodeWithContentDescription(label).assertIsNotEnabled().assert(reason)
        }
        assertEquals("retained", text.text())
    }

    @Test
    fun transferringImagesRemainPreviewableButLockedFilesCannotBeRemoved() {
        val previews = mutableListOf<Int>()
        compose.setContent {
            YoloTheme {
                ComposerAttachments(
                    AndroidComposerPlatform,
                    listOf(ComposerAttachment(7, "Screenshot")),
                    listOf(ComposerAttachment(8, "notes.txt")),
                    false,
                    previews::add,
                    { fail("Unexpected removal") },
                    transferring = true,
                )
            }
        }
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        compose
            .onNodeWithContentDescription(
                context.getString(R.string.prompt_transferring),
                useUnmergedTree = true,
            )
            .assertExists()
        compose.onNodeWithContentDescription("Datei entfernen: notes.txt").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Bild vergrößern: Screenshot").performClick()
        compose.runOnIdle { assertEquals(listOf(7), previews) }
    }

    @Test
    fun attachmentPreviewAndFileRemovalAreExplicitAndImagesHaveNoInlineDeleteControl() {
        val calls = mutableListOf<String>()
        compose.setContent {
            YoloTheme {
                ComposerAttachments(
                    AndroidComposerPlatform,
                    listOf(ComposerAttachment(7, "Screenshot")),
                    listOf(ComposerAttachment(8, "notes.txt")),
                    true,
                    { calls.add("preview:$it") },
                    { calls.add("remove:$it") },
                )
            }
        }
        compose.runOnIdle { assertTrue(calls.isEmpty()) }
        compose.onNodeWithContentDescription("Bild vergrößern: Screenshot").performClick()
        compose.onNodeWithContentDescription("Bild entfernen: Screenshot").assertDoesNotExist()
        compose.onNodeWithText("notes.txt").assertExists()
        compose.onNodeWithContentDescription("Datei entfernen: notes.txt").performClick()
        compose.runOnIdle { assertEquals(listOf("preview:7", "remove:8"), calls) }
    }
}
