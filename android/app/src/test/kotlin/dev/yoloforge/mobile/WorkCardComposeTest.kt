package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class WorkCardComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun cardsStackTitlePillColoredStatusCliAndRunnerFooterWithoutAgentHeading() {
        val width = mutableStateOf(240.dp)
        val color = mutableStateOf(FactoryColors.BLUE)
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(width.value)) {
                    WorkCardScreen(
                        WorkCard(
                            title = "Mein Auftrag",
                            reference = "DEMO-1",
                            status = "Implementieren",
                            color = color.value,
                            explanation = "Arbeitet am Auftrag",
                            footer = "Laptop · Modell / Provider",
                            activityRole = "Implementer",
                            milestones =
                                listOf(
                                    WorkMilestone(
                                        WorkMilestone.Icon.IMPLEMENTED,
                                        "Implementiert",
                                        FactoryColors.GREEN,
                                        false,
                                    )
                                ),
                        ),
                        listOf(
                            WorkPreviewLine(
                                AnnotatedString("CLI-Ausgabe"),
                                FactoryColors.TEXT,
                                false,
                            )
                        ),
                        {},
                    )
                }
            }
        }
        for (cardWidth in listOf(240.dp, 600.dp)) for (statusColor in
            listOf(
                FactoryColors.BLUE,
                FactoryColors.PURPLE,
                FactoryColors.RED,
                FactoryColors.AMBER,
                FactoryColors.GREEN,
            )) {
            compose.runOnIdle {
                width.value = cardWidth
                color.value = statusColor
            }
            fun bounds(text: String) =
                compose.onNodeWithText(text, useUnmergedTree = true).getUnclippedBoundsInRoot()
            val title = bounds("Mein Auftrag")
            val pill = bounds("DEMO-1: Implementieren")
            val status = bounds("Arbeitet am Auftrag")
            val cli = bounds("CLI-Ausgabe")
            val footer = bounds("Laptop · Modell / Provider")
            val icon =
                compose
                    .onNodeWithContentDescription("Implementiert", useUnmergedTree = true)
                    .getUnclippedBoundsInRoot()
            assertTrue(title.bottom <= pill.top)
            assertTrue(pill.bottom <= status.top)
            assertTrue(status.bottom <= cli.top)
            assertTrue(cli.bottom <= footer.top)
            assertTrue(footer.right <= icon.left)
            assertTrue(footer.top < icon.bottom && icon.top < footer.bottom)
            compose.onNodeWithText("Implementer", useUnmergedTree = true).assertDoesNotExist()
            compose
                .onNodeWithText("Arbeitet am Auftrag", useUnmergedTree = true)
                .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { action ->
                    val results = mutableListOf<TextLayoutResult>()
                    assertTrue(action(results))
                    assertEquals(Color(statusColor), results.single().layoutInput.style.color)
                }
        }
    }
}
