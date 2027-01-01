package dev.yoloforge.mobile

import android.net.Uri
import android.widget.LinearLayout
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

@OptIn(androidx.compose.ui.test.ExperimentalTestApi::class)
class IntentComposerComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun viewHostedActionsInheritReadableForegroundAndKeepVerticalSpacing() {
        var foreground = Color.Unspecified
        var expected = Color.Unspecified
        compose.setContent {
            YoloTheme {
                val color = LocalContentColor.current
                val onSurface = MaterialTheme.colorScheme.onSurface
                SideEffect {
                    foreground = color
                    expected = onSurface
                }
                Box(Modifier.width(360.dp).testTag("actions")) {
                    IntentComposerActions(
                        IntentComposerOptions(false, true, false, "Auto Runner"),
                        IntentSubmitMode.QUEUE,
                        false,
                        false,
                        null,
                        Events(),
                        {},
                    )
                }
            }
        }
        compose.runOnIdle {
            assertEquals(Color(FactoryStyle.TEXT), expected)
            assertEquals(expected, foreground)
        }
        val row = compose.onNodeWithTag("actions").getUnclippedBoundsInRoot()
        for (description in listOf("Erweiterte Optionen", "Bilder und Dateien hinzufügen")) {
            val button =
                compose.onNodeWithContentDescription(description).getUnclippedBoundsInRoot()
            assertTrue("Space above $description", button.top - row.top >= 8.dp)
            assertTrue("Space below $description", row.bottom - button.bottom >= 8.dp)
        }
    }

    private class Events : IntentComposerEvents {
        val calls = mutableListOf<String>()

        override fun chooseModel() {
            calls.add("model")
        }

        override fun chooseMcps() {
            calls.add("mcps")
        }

        override fun chooseDependencies() {
            calls.add("dependencies")
        }

        override fun removeDependency(id: String) {
            calls.add("remove-dependency:$id")
        }

        override fun chooseRunner() {
            calls.add("runner")
        }

        override fun toggleGrillMe() {
            calls.add("grill")
        }

        override fun toggleProjectKnowledge() {
            calls.add("knowledge")
        }

        override fun pickAttachment() {
            calls.add("attach")
        }

        override fun pasteImage(uri: Uri) {
            calls.add("paste:$uri")
        }

        override fun deleteDraft() {
            calls.add("delete")
        }

        override fun submit(mode: IntentSubmitMode) {
            calls.add("submit:${mode.name}")
        }

        override fun modeChanged(mode: IntentSubmitMode) {
            calls.add("mode:${mode.name}")
        }

        override fun draftChanged() {
            calls.add("draft")
        }
    }

    @Test
    fun modeSelectionAndAdvancedActionsAreExplicitAndRecompositionNeverSubmits() {
        val events = Events()
        val mode = mutableStateOf(IntentSubmitMode.QUEUE)
        val options = mutableStateOf(IntentComposerOptions(false, true, true, "Auto Runner"))
        compose.setContent {
            Box(Modifier.width(320.dp)) {
                YoloTheme {
                    IntentComposerActions(options.value, mode.value, false, false, null, events) {
                        mode.value = it
                        events.modeChanged(it)
                    }
                }
            }
        }
        compose.runOnIdle {
            options.value = options.value.copy(grillMe = true)
            assertTrue(events.calls.isEmpty())
        }
        compose.onNodeWithContentDescription("Einreichmodus wählen").performClick()
        compose.onNodeWithText("Entwurf & neu").performClick()
        assertEquals(listOf("mode:DRAFT_NEXT"), events.calls)
        compose.onNodeWithText("Entwurf & neu").performClick()
        assertEquals("submit:DRAFT_NEXT", events.calls.last())
        compose.onNodeWithContentDescription("Erweiterte Optionen").performClick()
        compose.onNodeWithText("Runner: Auto Runner").performClick()
        assertEquals("runner", events.calls.last())
        compose.onNodeWithContentDescription("Bilder und Dateien hinzufügen").performClick()
        assertEquals("attach", events.calls.last())
    }

    @Test
    fun intentEnterKeepsMultilineTextAndOnlyTheSubmitButtonRequestsSubmission() {
        val events = Events()
        lateinit var editor: IntentComposer
        compose.setContent {
            AndroidView(
                factory = { context ->
                    editor =
                        IntentComposer(
                            context,
                            "Initial prompt",
                            ArrayList(),
                            ArrayList(),
                            false,
                            IntentSubmitMode.DRAFT,
                            false,
                            null,
                            events,
                            { _, _ -> fail("Unexpected image preview") },
                        )
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        addView(editor.body)
                        addView(editor.actions)
                    }
                }
            )
        }
        val input = compose.onNodeWithContentDescription("Was soll bearbeitet werden?")
        input.performTextReplacement("first line")
        input.performKeyInput { pressKey(Key.Enter) }
        compose.runOnIdle {
            assertTrue(editor.text().contains('\n'))
            assertTrue(events.calls.isEmpty())
        }
        compose.onNodeWithText("Entwurf").performClick()
        compose.runOnIdle { assertEquals(listOf("submit:DRAFT"), events.calls) }
    }

    @Test
    fun queuedEditorHasOneSaveActionAndImageDeletionRemainsAnExplicitPreviewAction() {
        val events = Events()
        val image = JSONObject().put("name", "Screenshot").put("data", "")
        val pictures = arrayListOf(image)
        var remove: (() -> Unit)? = null
        compose.setContent {
            AndroidView(
                factory = { context ->
                    val editor =
                        IntentComposer(
                            context,
                            "retained",
                            pictures,
                            ArrayList(),
                            true,
                            IntentSubmitMode.SAVE,
                            false,
                            null,
                            events,
                            { captured, deletion ->
                                assertSame(image, captured)
                                remove = deletion
                            },
                        )
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        addView(editor.body)
                        addView(editor.actions)
                    }
                }
            )
        }
        compose.onNodeWithContentDescription("Einreichmodus wählen").assertDoesNotExist()
        compose.onNodeWithText("Speichern").assertIsDisplayed()
        compose.onNodeWithContentDescription("Bild vergrößern: Screenshot").performClick()
        compose.runOnIdle {
            assertEquals(1, pictures.size)
            assertTrue(events.calls.isEmpty())
            requireNotNull(remove)()
        }
        compose.onNodeWithContentDescription("Bild vergrößern: Screenshot").assertDoesNotExist()
        compose.runOnIdle {
            assertTrue(pictures.isEmpty())
            assertEquals(listOf("draft"), events.calls)
        }
    }
}
