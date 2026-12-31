package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class FormComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun typedConditionsChangeVisibilityWithoutDiscardingTheOtherFieldDraft() {
        val form =
            FormModel(
                JSONArray(
                    """[
            {"key":"count","type":"integer","default":3},
            {"key":"conditional","title":"Additional answer","type":"string","required":true,"when":[{"key":"count","op":"eq","value":9}]},
            {"key":"retained","type":"string","default":"kept","when":[{"key":"count","op":"neq","value":9}]}
        ]"""
                ),
                null,
            )
        compose.setContent {
            val fields by form.state.collectAsStateWithLifecycle()
            YoloTheme { FormScreen(fields, form::text, form::check, form::select) }
        }
        compose.onNodeWithContentDescription("conditional").assertDoesNotExist()
        compose.onNodeWithContentDescription("count").performTextReplacement("9")
        compose.onNodeWithContentDescription("conditional").assertIsDisplayed()
        compose.onNodeWithContentDescription("retained").assertDoesNotExist()
        compose.onNodeWithContentDescription("conditional").performTextReplacement("ready")
        compose.runOnIdle {
            assertEquals(9L, form.answer().getLong("count"))
            assertEquals("ready", form.answer().getString("conditional"))
            assertEquals("kept", form.draft().getString("retained"))
        }
    }

    @Test
    fun choicesAndSuggestionsChangeOnlyTheirOwnTypedFields() {
        val form =
            FormModel(
                JSONArray(
                    """[
            {"key":"features","type":"multiselect","custom":true,"options":[{"value":"mouse","label":"Maussteuerung"}]},
            {"key":"selection","title":"Selection","type":"integer","options":[{"value":1,"label":"One"},{"value":2,"label":"Two"}]},
            {"key":"name","type":"string","custom":true,"options":[{"value":"chosen","label":"Use suggestion"}]}
        ]"""
                ),
                null,
            )
        compose.setContent {
            val fields by form.state.collectAsStateWithLifecycle()
            YoloTheme { FormScreen(fields, form::text, form::check, form::select) }
        }
        compose.onNodeWithText("Maussteuerung").performClick()
        compose.onNodeWithContentDescription("features").performTextReplacement("own\nmouse")
        compose.onNodeWithContentDescription("Selection").performClick()
        compose.onNodeWithText("Two").performClick()
        compose.onNodeWithText("Use suggestion").performClick()
        compose.runOnIdle {
            val answer = form.answer()
            assertEquals("""["mouse","own"]""", answer.getJSONArray("features").toString())
            assertEquals(2L, answer.getLong("selection"))
            assertEquals("chosen", answer.getString("name"))
        }
    }
}
