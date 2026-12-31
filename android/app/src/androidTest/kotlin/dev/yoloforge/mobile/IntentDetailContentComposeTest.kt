package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class IntentDetailContentComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun literalPromptKeepsAllOriginalWhitespaceAndUnknownMarkup() {
        val text = "  literal {\"key\": true}\n**unbekannt**  \n"
        // Explicit literal projection exercises the non-Markdown branch without changing input.
        compose.setContent { YoloTheme { IntentPromptScreen(IntentPromptContent(text, null)) } }
        compose.onNodeWithText(text, useUnmergedTree = true).assertExists()
    }

    @Test
    fun historyKeepsLiteralMessagesFactoryOriginAndIndependentExplicitActions() {
        val entry =
            IntentHistoryEntry(123, "**Literaltext**\nzweite Zeile", "warning", "prompt", "run")
        var state by
            mutableStateOf(IntentDetailReads(entries = listOf(entry), before = 10, loaded = true))
        var opens = 0
        var loads = 0
        compose.setContent {
            YoloTheme {
                IntentHistoryScreen(
                    state,
                    listOf(IntentHistoryRow(entry, "Factory-Prompt", { opens++ })),
                    { loads++ },
                )
            }
        }
        compose.onNodeWithText(entry.message, useUnmergedTree = true).assertExists()
        val image = compose.onNodeWithTag("intent-history-row").captureToImage().toPixelMap()
        assertEquals(FactoryStyle.PETROL, image[1, image.height / 2].toArgb())
        compose.runOnIdle {
            assertEquals(0, opens)
            assertEquals(0, loads)
        }
        compose.onNodeWithText("OpenCode anzeigen").performClick()
        compose.onNodeWithContentDescription("Ältere Einträge laden").performClick()
        compose.runOnIdle {
            assertEquals(1, opens)
            assertEquals(1, loads)
            state = state.copy(loading = true)
        }
        compose
            .onNodeWithContentDescription("Ältere Einträge laden")
            .assertIsNotEnabled()
            .assert(
                SemanticsMatcher.expectValue(
                    SemanticsProperties.StateDescription,
                    "Der Intent-Verlauf wird gerade geladen.",
                )
            )
    }
}
