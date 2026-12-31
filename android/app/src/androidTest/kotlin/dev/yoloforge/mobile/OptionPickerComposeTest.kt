package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.material3.Text
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class OptionPickerComposeTest {
    @get:Rule val compose = createComposeRule()

    private fun context(): Context {
        lateinit var context: Context
        compose.setContent {
            context = LocalContext.current
            Text("Underlying conversation")
        }
        return compose.runOnIdle { context }
    }

    @Test
    fun sessionModelIsLocalUntilSaveAndCancelDoesNotCallTheCaller() {
        val context = context()
        val calls = mutableListOf<Int>()
        lateinit var dialog: ChoicePickerDialog
        compose.runOnIdle {
            dialog =
                ChoicePickerDialog(
                    context,
                    "Modell ändern",
                    listOf("Default", "Model B"),
                    0,
                    false,
                    "Gilt ab dem nächsten OpenCode-Turn.",
                    calls::add,
                )
            dialog.show()
        }
        try {
            compose.onNodeWithText("Model B").performClick()
            compose.runOnIdle { assertTrue(calls.isEmpty()) }
            compose.onNodeWithText("Abbrechen").performClick()
            compose.runOnIdle {
                assertFalse(dialog.isShowing)
                assertTrue(calls.isEmpty())
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun sessionModelSaveCommitsTheChosenIndexOnceAndReturnsToTheExistingConversation() {
        val context = context()
        val calls = mutableListOf<Int>()
        lateinit var dialog: ChoicePickerDialog
        compose.runOnIdle {
            dialog =
                ChoicePickerDialog(
                    context,
                    "Modell ändern",
                    listOf("Default", "Model B"),
                    0,
                    false,
                    null,
                    calls::add,
                )
            dialog.show()
        }
        try {
            compose.onNodeWithText("Model B").performClick()
            compose.onNodeWithText("Speichern").performClick()
            compose.onNodeWithText("Underlying conversation").assertIsDisplayed()
            compose.runOnIdle {
                assertEquals(listOf(1), calls)
                assertFalse(dialog.isShowing)
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun intentRunnerCommitsOnSelectionWithoutAnExtraSaveAction() {
        val context = context()
        val calls = mutableListOf<Int>()
        lateinit var dialog: ChoicePickerDialog
        compose.runOnIdle {
            dialog =
                ChoicePickerDialog(
                    context,
                    "Runner wählen",
                    listOf("Auto Runner", "Runner B"),
                    0,
                    true,
                    null,
                    calls::add,
                )
            dialog.show()
        }
        try {
            compose.onNodeWithText("Speichern").assertDoesNotExist()
            compose.onNodeWithText("Runner B").performClick()
            compose.runOnIdle {
                assertEquals(listOf(1), calls)
                assertFalse(dialog.isShowing)
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun mcpRefreshUsesStableIdsAndRequiredChoicesNeverEnterTheOptionalSave() {
        val context = context()
        val calls = mutableListOf<Set<String>>()
        lateinit var dialog: McpPickerDialog
        compose.runOnIdle {
            dialog =
                McpPickerDialog(context, "MCPs", emptyList(), listOf("saved"), null, calls::add)
            dialog.show()
            dialog.replaceChoices(
                listOf(
                    McpChoice("required", "Required", true),
                    McpChoice("saved", "Renamed saved", false),
                    McpChoice("new", "New optional", false),
                ),
                false,
            )
        }
        try {
            val required =
                InstrumentationRegistry.getInstrumentation()
                    .targetContext
                    .getString(R.string.mcp_required_name, "Required")
            compose.onNodeWithText(required).assertIsOn().assertIsNotEnabled()
            compose.onNodeWithText("Renamed saved").assertIsOn()
            compose.onNodeWithText("New optional").performClick()
            compose.runOnIdle { assertTrue(calls.isEmpty()) }
            compose.onNodeWithText("Speichern").performClick()
            compose.runOnIdle { assertEquals(listOf(linkedSetOf("saved", "new")), calls) }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun mcpCancelAfterLocalEditsNeverCommits() {
        val context = context()
        var calls = 0
        lateinit var dialog: McpPickerDialog
        compose.runOnIdle {
            dialog =
                McpPickerDialog(
                    context,
                    "MCPs ändern",
                    listOf(McpChoice("optional", "Optional", false)),
                    emptyList(),
                    null,
                ) {
                    calls++
                }
            dialog.show()
        }
        try {
            compose.onNodeWithText("Optional").performClick()
            compose.onNodeWithText("Abbrechen").performClick()
            compose.runOnIdle {
                assertEquals(0, calls)
                assertFalse(dialog.isShowing)
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }
}
