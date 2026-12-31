package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryColors.AMBER
import dev.yoloforge.mobile.FactoryColors.BLUE
import dev.yoloforge.mobile.FactoryColors.GREEN
import dev.yoloforge.mobile.FactoryColors.MUTED
import dev.yoloforge.mobile.FactoryColors.RED
import kotlin.test.Test
import kotlin.test.assertEquals

class InfrastructureCardsTest {
    @Test
    fun runnerCardKeepsAllDiagnosticsAndOnlyRepeatsEachCleanupActionOnceInTheCompactView() {
        val cleanup = "Intent-Bereinigung: wird wiederholt"
        val card =
            RunnerCard(
                address = "192.0.2.1",
                versions = "v1.2.3",
                type = "Chats & Intents",
                sync = "Sync aktuell",
                syncColor = GREEN,
                problems =
                    listOf(
                        RunnerProblem("$cleanup\r\nErster Auftrag", AMBER),
                        RunnerProblem("$cleanup\nZweiter Auftrag", AMBER),
                        RunnerProblem("OpenCode: nicht erreichbar", RED),
                    ),
                resources = listOf("CPU 1 % · RAM 100 MiB"),
            )
        assertEquals("3 Probleme", card.problemSummary)
        assertEquals(RED, card.problemColor)
        assertEquals(listOf(RunnerProblem(cleanup, AMBER)), card.compactProblems)
        assertEquals(
            listOf(
                "192.0.2.1",
                "v1.2.3",
                "Chats & Intents",
                "Sync aktuell",
                "$cleanup\r\nErster Auftrag",
                "$cleanup\nZweiter Auftrag",
                "OpenCode: nicht erreichbar",
                "CPU 1 % · RAM 100 MiB",
            ),
            card.facts(),
        )
    }

    @Test
    fun runnerSyncDistinguishesUnavailableOfflineBlockedAndActiveAggregateStates() {
        assertEquals(
            "Sync-Status unbekannt" to MUTED,
            infrastructureRunnerSync(null, 0, 0, false, true),
        )
        assertEquals("Keine Sync-Projekte" to MUTED, infrastructureRunnerSync(0, 0, 0, false, true))
        assertEquals("Sync aktuell" to GREEN, infrastructureRunnerSync(2, 0, 0, false, true))
        assertEquals(
            "Sync zuletzt aktuell" to MUTED,
            infrastructureRunnerSync(2, 0, 0, false, false),
        )
        assertEquals(
            "2 Projekte hinterher" to MUTED,
            infrastructureRunnerSync(2, 2, 1, true, false),
        )
        assertEquals(
            "1 Projekt hinterher · Sync läuft" to BLUE,
            infrastructureRunnerSync(2, 1, 0, true, true),
        )
        assertEquals(
            "2 Projekte hinterher · Sync blockiert · Andere Syncs laufen" to BLUE,
            infrastructureRunnerSync(2, 2, 1, true, true),
        )
        assertEquals(
            "1 Projekt hinterher · Sync blockiert" to AMBER,
            infrastructureRunnerSync(2, 1, 1, false, true),
        )
    }
}
