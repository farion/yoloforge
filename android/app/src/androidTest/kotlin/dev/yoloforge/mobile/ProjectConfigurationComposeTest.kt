package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ProjectConfigurationComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun settingsKeepLastInputWhenValidationFailsAndDoNotSubmitOnRecomposition() {
        val state =
            ProjectEditorState(
                JSONObject("""{"repository":"repo","base_branch":"main","revision":4}""")
                    .configurationSnapshot()
            )
        val saved = ArrayList<JSONObject>()
        compose.setContent {
            YoloTheme {
                Column {
                    ProjectEditorScreen(state) {}
                    CollectionAction("Speichern") {
                        state.submit("request")?.toJson()?.let(saved::add)
                    }
                }
            }
        }
        compose.onNodeWithText("Speichern").performClick()
        compose.onNodeWithText("Projektname fehlt.").assertExists()
        compose
            .onNodeWithContentDescription("Name des Projekts")
            .performTextReplacement("Letzter Name")
        compose.onNodeWithContentDescription("z. B. PROJ").performTextReplacement("test")
        compose.runOnIdle { assertTrue(saved.isEmpty()) }
        compose.onNodeWithText("Speichern").performClick()
        compose.runOnIdle {
            assertEquals("Letzter Name", saved.single().getString("name"))
            assertEquals("TEST", saved.single().getString("key"))
        }
    }

    @Test
    fun localImportStaysExplicitlyUnavailableAndCreateRequiresARealClick() {
        var creates = 0
        compose.setContent { YoloTheme { AndroidProjectAddScreen { creates++ } } }
        val create = compose.onNodeWithText("Neues Projekt").assertIsDisplayed().assertIsEnabled()
        val local =
            compose
                .onNodeWithText("Lokalen Ordner importieren")
                .assertIsDisplayed()
                .assertIsNotEnabled()
        val first = create.fetchSemanticsNode().boundsInRoot
        val second = local.fetchSemanticsNode().boundsInRoot
        assertTrue("Project tiles overlap: $first / $second", first.right <= second.left)
        compose.runOnIdle { assertEquals(0, creates) }
        create.performClick()
        compose.runOnIdle { assertEquals(1, creates) }
    }
}
