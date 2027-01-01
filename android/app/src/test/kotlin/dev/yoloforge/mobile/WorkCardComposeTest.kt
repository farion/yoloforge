package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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
            val title = bounds("DEMO-1: Mein Auftrag")
            val pill = bounds("Implementieren")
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
            for (text in
                listOf(
                    "DEMO-1: Mein Auftrag",
                    "Implementieren",
                    "Arbeitet am Auftrag",
                    "— Tks",
                    "CLI-Ausgabe",
                    "Laptop · Modell / Provider",
                )) {
                compose.onNodeWithText(text, useUnmergedTree = true).performSemanticsAction(
                    SemanticsActions.GetTextLayoutResult
                ) { action ->
                    val results = mutableListOf<TextLayoutResult>()
                    assertTrue(action(results))
                    assertEquals(text, 12.sp, results.single().layoutInput.style.fontSize)
                }
            }
        }
    }

    @Test
    fun repeatedStatusExplanationDoesNotReserveAnotherLine() {
        val explanation = mutableStateOf("Fertig")
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(300.dp)) {
                    WorkCardScreen(
                        WorkCard(
                            "Titel",
                            "DEMO-1",
                            "Fertig",
                            FactoryColors.GREEN,
                            explanation = explanation.value,
                        ),
                        emptyList(),
                        {},
                    )
                }
            }
        }
        compose.onAllNodesWithText("Fertig", useUnmergedTree = true).assertCountEquals(1)
        fun tokenBounds() =
            compose.onNodeWithText("— Tks", useUnmergedTree = true).getUnclippedBoundsInRoot()
        val repeated = tokenBounds()
        compose.runOnIdle { explanation.value = "" }
        assertEquals(repeated, tokenBounds())
        compose.runOnIdle { explanation.value = "Ergebnis liegt zur Prüfung bereit." }
        compose.onNodeWithText("Ergebnis liegt zur Prüfung bereit.").assertExists()
        val detailed = tokenBounds()
        assertTrue(
            "Tokenzeile: vorher=$repeated, mit Erklärung=$detailed",
            repeated.top < detailed.top,
        )
    }

    @Test
    fun overviewTitlesWrapCompletelyAndPushTheStatusBelowTheTitle() {
        val width = mutableStateOf(240.dp)
        val wrap = mutableStateOf(true)
        val title = "Abhängigkeiten und Suchoberfläche verbessern ".repeat(8).trim()
        val heading = "DEMO-1234: $title"
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(width.value)) {
                    WorkCardScreen(
                        WorkCard(
                            title,
                            "DEMO-1234",
                            "Implementieren",
                            FactoryColors.BLUE,
                            explanation = "Arbeitet am Auftrag",
                            wrapTitle = wrap.value,
                        ),
                        emptyList(),
                        {},
                    )
                }
            }
        }
        for (cardWidth in listOf(240.dp, 600.dp)) {
            compose.runOnIdle { width.value = cardWidth }
            val node = compose.onNodeWithText(heading, useUnmergedTree = true)
            node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { action ->
                val results = mutableListOf<TextLayoutResult>()
                assertTrue(action(results))
                val layout = results.single()
                assertTrue(layout.lineCount > 1)
                assertFalse(layout.hasVisualOverflow)
                assertEquals(heading.length, layout.getLineEnd(layout.lineCount - 1))
            }
            val pill =
                compose
                    .onNodeWithText("Implementieren", useUnmergedTree = true)
                    .getUnclippedBoundsInRoot()
            assertTrue(node.getUnclippedBoundsInRoot().bottom <= pill.top)
        }
        compose.runOnIdle { wrap.value = false }
        compose.onNodeWithText(heading, useUnmergedTree = true).performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) { action ->
            val results = mutableListOf<TextLayoutResult>()
            assertTrue(action(results))
            assertEquals(1, results.single().lineCount)
            assertTrue(results.single().isLineEllipsized(0))
        }
    }
}
