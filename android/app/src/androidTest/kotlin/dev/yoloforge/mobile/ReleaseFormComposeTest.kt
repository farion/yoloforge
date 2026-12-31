package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ReleaseFormComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun renderedControlsKeepNullBooleansRunnerChoiceAndLastTextUntilExplicitValidatedSubmission() {
        val form =
            ReleaseFormState(
                listOf(
                    JSONObject("""{"key":"title","label":"Titel","kind":"text","required":true}"""),
                    JSONObject("""{"key":"flag","label":"Flag","kind":"checkbox"}"""),
                    JSONObject("""{"key":"number","label":"Anzahl","kind":"number","default":2}"""),
                ),
                listOf(
                    JSONObject("""{"id":"one","name":"One"}"""),
                    JSONObject("""{"id":"two","name":"Two"}"""),
                ),
                true,
                "two",
            )
        val submissions = ArrayList<JSONObject>()
        compose.setContent {
            YoloTheme {
                Column {
                    ReleaseFormScreen(form)
                    CollectionAction("Release starten") {
                        form.values()?.let { submissions.add(it.put("runner", form.runnerId())) }
                    }
                }
            }
        }
        compose.runOnIdle {
            assertTrue(submissions.isEmpty())
            assertEquals(JSONObject.NULL, form.choices["flag"])
        }
        compose.onNodeWithText("Release starten").performClick()
        compose.onNodeWithText("Pflichtfeld").assertExists()
        compose.onNodeWithContentDescription("Titel").performTextReplacement("Letzte Eingabe")
        compose.onNodeWithContentDescription("Anzahl").performTextReplacement("-3.5")
        compose.onNodeWithContentDescription("Flag").performClick()
        compose.onNodeWithText("Nein").performClick()
        compose.onNodeWithContentDescription("Release-Runner").performClick()
        compose.onNodeWithText("One").performClick()
        compose.runOnIdle { assertTrue(submissions.isEmpty()) }
        compose.onNodeWithText("Release starten").performClick()
        compose.runOnIdle {
            val values = submissions.single()
            assertEquals("Letzte Eingabe", values.getString("title"))
            assertFalse(values.getBoolean("flag"))
            assertEquals(-3.5, values.getDouble("number"), 0.0)
            assertEquals("one", values.getString("runner"))
        }
    }
}
