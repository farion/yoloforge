package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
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
        val state = ProjectEditorState(JSONObject("""{"repository":"repo","base_branch":"main"}"""))
        val saved = ArrayList<JSONObject>()
        compose.setContent {
            YoloTheme {
                Column {
                    ProjectEditorScreen(state) {}
                    CollectionAction("Speichern") { state.body("request", 4)?.let(saved::add) }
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
        compose.setContent { YoloTheme { ProjectAddScreen { creates++ } } }
        compose.onNodeWithText("Lokalen Ordner importieren").assertIsNotEnabled()
        compose.runOnIdle { assertEquals(0, creates) }
        compose.onNodeWithText("Neues Projekt").performClick()
        compose.runOnIdle { assertEquals(1, creates) }
    }
}
