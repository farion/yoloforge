package dev.yoloforge.mobile

import androidx.compose.ui.graphics.Color
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class WorkCardTest {
    @Test
    fun runnerIsMarkedInMetadataOrFooterWithoutRepeatingTheOfflineLabel() {
        val runner = RunnerPresentation(savedName = "Laptop", snapshotOffline = true)
        val card =
            WorkCard(
                title = "Titel",
                reference = "DEMO-1",
                status = "Wartet",
                color = FactoryColors.BLUE,
                metadata = "Laptop · Modell",
                footer = "Laptop",
                runner = runner,
            )
        assertEquals("DEMO-1: Wartet", card.statusLabel())
        assertEquals("Laptop (offline) · Modell", card.metadataText())
        assertEquals("Laptop", card.footerText())
        val compact = card.copy(compact = true, metadata = "")
        assertEquals("", compact.metadataText())
        assertEquals("Laptop (offline)", compact.footerText())
        val wrapped = card.copy(wrapFooter = true)
        assertEquals("Laptop · Modell", wrapped.metadataText())
        assertEquals("Laptop (offline)", wrapped.footerText())
        val runnerStatus = card.copy(reference = "", status = "Wartet: Laptop")
        assertEquals("Wartet: Laptop (offline)", runnerStatus.statusLabel())
        assertEquals("Laptop · Modell", runnerStatus.metadataText())
        assertEquals(FactoryColors.MUTED, runner.color(FactoryColors.AMBER))
    }

    @Test
    fun acceptanceColorsCoverOnlyTheLineCountsNotSpacingOrTokens() {
        val stats = AcceptanceStats("+12", "-3", "100 Tks").annotatedText()
        assertEquals("+12  -3  100 Tks", stats.text)
        assertEquals(
            listOf(
                Triple(0, 3, Color(FactoryColors.GREEN)),
                Triple(5, 7, Color(FactoryColors.RED)),
            ),
            stats.spanStyles.map { Triple(it.start, it.end, it.item.color) },
        )
        val tokens = AcceptanceStats("", "", "100 Tks").annotatedText()
        assertEquals("100 Tks", tokens.text)
        assertTrue(tokens.spanStyles.isEmpty())
    }

    @Test
    fun technicalWaitUsesBlueUntilItsDeadlineAndAmberFromThenOn() {
        val since = 1_000_000L
        assertEquals(
            FactoryColors.BLUE,
            intentWaitColorAt(IntentState.WaitingRunner, since, since + 59_999L),
        )
        assertEquals(
            FactoryColors.AMBER,
            intentWaitColorAt(IntentState.WaitingRunner, since, since + 60_000L),
        )
        assertEquals(
            FactoryColors.BLUE,
            intentWaitColorAt(IntentState.ExecutionCompactionReconciling, since, Long.MAX_VALUE),
        )
    }
}
