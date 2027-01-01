package dev.yoloforge.mobile

import androidx.compose.ui.graphics.Color
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class WorkCardTest {
    @Test
    fun repeatedStatusExplanationIsOmittedButAdditionalInformationIsKept() {
        val card = WorkCard("Titel", "", "Wartet auf Start", FactoryColors.BLUE)
        assertNull(card.explanationText())
        assertNull(card.copy(explanation = " Wartet  auf\nStart ").explanationText())
        assertEquals(
            "Wartet auf Start: Laptop offline",
            card.copy(explanation = "Wartet auf Start: Laptop offline").explanationText(),
        )
    }

    @Test
    fun runnerAndMetadataShareTheFooterWithoutRepeatingTheOfflineLabel() {
        val runner = RunnerPresentation(savedName = "Laptop", snapshotOffline = true)
        val card =
            WorkCard(
                title = "Titel",
                reference = "DEMO-1",
                status = "Wartet",
                color = FactoryColors.BLUE,
                metadata = "Laptop · Modell",
                footer = "Zuletzt aktiv heute",
                runner = runner,
            )
        assertEquals("Wartet", card.statusLabel())
        assertEquals("DEMO-1: Titel", card.titleText().text)
        assertEquals("— Tks", card.tokenText().text)
        assertEquals("Laptop (offline) · Modell · Zuletzt aktiv heute", card.footerText())
        val compact = card.copy(compact = true, metadata = "", footer = "Laptop")
        assertEquals("Laptop (offline)", compact.footerText())
        val wrapped = card.copy(wrapFooter = true)
        assertEquals("Laptop (offline) · Modell · Zuletzt aktiv heute", wrapped.footerText())
        val runnerStatus = card.copy(reference = "", status = "Wartet: Laptop")
        assertEquals("Wartet: Laptop (offline)", runnerStatus.statusLabel())
        assertEquals("Laptop · Modell · Zuletzt aktiv heute", runnerStatus.footerText())
        assertEquals(FactoryColors.MUTED, runner.color(FactoryColors.AMBER))
    }

    @Test
    fun acceptanceColorsCoverOnlyTheLineCountsNotSpacingOrTokens() {
        val stats = AcceptanceStats("+12", "-3", "100 Tks").annotatedText()
        assertEquals("100 Tks  +12  -3", stats.text)
        assertEquals(
            listOf(
                Triple(9, 12, Color(FactoryColors.GREEN)),
                Triple(14, 16, Color(FactoryColors.RED)),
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
