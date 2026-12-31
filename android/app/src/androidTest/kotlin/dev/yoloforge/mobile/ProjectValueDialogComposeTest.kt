package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.material3.Text
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ProjectValueDialogComposeTest {
    @get:Rule val compose = createComposeRule()

    private fun context(): Context {
        lateinit var context: Context
        compose.setContent {
            context = LocalContext.current
            Text("Existing page")
        }
        return compose.runOnIdle { context }
    }

    @Test
    fun secretReplacementIsHiddenInitiallyAndUncheckingErasesItsVolatileInput() {
        val context = context()
        val host =
            object : ProjectValueMutationDialog.Host {
                override fun refreshed() = fail("Must not reload")

                override fun error(message: String) = fail(message)
            }
        lateinit var dialog: ProjectValueEditorDialog
        compose.runOnIdle {
            dialog =
                ProjectValueEditorDialog(
                    context,
                    JSONObject(),
                    JSONObject()
                        .put("key", "TOKEN")
                        .put("description", "existing")
                        .put("value", "never display"),
                    "secret",
                    "/values",
                    {
                        fail("Must not request")
                        throw AssertionError()
                    },
                    host,
                )
            dialog.show()
        }
        try {
            compose.onNodeWithContentDescription("Secret").assertDoesNotExist()
            compose.onNodeWithText("never display").assertDoesNotExist()
            val label =
                InstrumentationRegistry.getInstrumentation()
                    .targetContext
                    .getString(R.string.secret_replace)
            compose.onNodeWithText(label).performClick()
            compose.onNodeWithContentDescription("Secret").performTextReplacement("ephemeral")
            compose.onNodeWithText(label).performClick()
            compose.onNodeWithContentDescription("Secret").assertDoesNotExist()
            compose.onNodeWithText(label).performClick()
            assertEquals(
                "",
                compose
                    .onNodeWithContentDescription("Secret")
                    .fetchSemanticsNode()
                    .config[SemanticsProperties.EditableText]
                    .text,
            )
            compose.onNodeWithText("Abbrechen").performClick()
            compose.onNodeWithText("Existing page").assertIsDisplayed()
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun invalidInputNeverAcquiresAClientAndUnavailableClientKeepsTheDialogEditable() {
        val context = context()
        var clients = 0
        val errors = mutableListOf<String>()
        lateinit var dialog: ProjectValueEditorDialog
        compose.runOnIdle {
            dialog =
                ProjectValueEditorDialog(
                    context,
                    JSONObject(),
                    null,
                    "value",
                    "/values",
                    {
                        clients++
                        throw IllegalStateException("offline")
                    },
                    object : ProjectValueMutationDialog.Host {
                        override fun refreshed() = fail("Must not reload")

                        override fun error(message: String) {
                            errors.add(message)
                        }
                    },
                )
            dialog.show()
        }
        try {
            compose.onNodeWithText("Speichern").performClick()
            compose.runOnIdle { assertEquals(0, clients) }
            compose.onNodeWithText("Beschreibung fehlt.").assertIsDisplayed()
            compose.onNodeWithContentDescription("Key").performTextReplacement("DEPLOY_URL")
            compose
                .onNodeWithContentDescription("Beschreibung")
                .performTextReplacement("Destination")
            compose.onNodeWithContentDescription("Wert").performTextReplacement("exact value")
            compose.onNodeWithText("Speichern").performClick()
            compose.runOnIdle {
                assertEquals(1, clients)
                assertEquals(listOf("Keine Verbindung zur Factory."), errors)
                assertTrue(dialog.isShowing)
            }
            compose.onNodeWithContentDescription("Wert").performTextReplacement("changed")
            compose.onNodeWithText("Abbrechen").performClick()
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }
}
