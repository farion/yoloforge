package dev.yoloforge.mobile

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performMouseInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.sp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class IntentCardTooltipComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun hoverShowsPromptDependenciesAndCliWithoutRepeatingCardMetadata() {
        compose.setContent {
            YoloTheme {
                WorkCardScreen(
                    WorkCard(
                        title = "Title",
                        reference = "TEST-7",
                        status = "Implementieren",
                        color = FactoryColors.BLUE,
                        tokens = "987 Tks",
                        footer = "Runner · Model",
                        tooltipPrompt = "Original prompt",
                        tooltipDependencies = "Abhängigkeiten: TEST-6 · Voraussetzung",
                        showInlineActivity = false,
                    ),
                    (0..11).map {
                        WorkPreviewLine(AnnotatedString("Line $it"), FactoryColors.TEXT, false)
                    },
                    {},
                )
            }
        }
        compose.onNodeWithText("Line 11", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithContentDescription("Title").performMouseInput { enter() }
        compose.mainClock.advanceTimeBy(1000)
        compose.waitForIdle()
        compose.onNodeWithText("Original prompt", useUnmergedTree = true).assertExists()
        compose
            .onNodeWithText("Abhängigkeiten: TEST-6 · Voraussetzung", useUnmergedTree = true)
            .assertExists()
        for (index in 2..11) compose
            .onNodeWithText("Line $index", useUnmergedTree = true)
            .assertExists()
        compose.onNodeWithText("Line 1", useUnmergedTree = true).assertDoesNotExist()
        for (label in
            listOf("Original prompt", "Abhängigkeiten: TEST-6 · Voraussetzung", "Line 11")) {
            val layouts = mutableListOf<TextLayoutResult>()
            compose.onNodeWithText(label, useUnmergedTree = true).performSemanticsAction(
                SemanticsActions.GetTextLayoutResult
            ) {
                it(layouts)
            }
            assertEquals(12.sp, layouts.single().layoutInput.style.fontSize)
        }
        for (label in
            listOf("TEST-7: Title", "Implementieren", "987 Tks", "Runner · Model")) compose
            .onAllNodesWithText(label, useUnmergedTree = true)
            .assertCountEquals(1)
    }
}
