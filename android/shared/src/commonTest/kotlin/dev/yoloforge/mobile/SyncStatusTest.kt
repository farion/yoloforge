package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class SyncStatusTest {
    @Test
    fun activeSyncWinsOverConflictAndChangesWinOverPassiveWaits() {
        val waiting = setOf(SyncStatus.CHECKOUT_WAITING, SyncStatus.AUTO_SUBMIT)
        assertEquals(SyncStatus.RUNNING, syncSummary(true, true, waiting + SyncStatus.RUNNING))
        assertEquals(SyncStatus.RETRYING, syncSummary(true, true, waiting))
        assertEquals(SyncStatus.AUTO_SUBMIT, syncSummary(true, false, waiting))
        assertEquals(
            SyncStatus.LOCAL_CHANGES,
            syncSummary(true, false, waiting + SyncStatus.CHECKOUT_CHANGES),
        )
        assertEquals(SyncStatus.UNKNOWN, syncSummary(false, false, emptySet()))
    }

    @Test
    fun confirmationsRequireBothCurrentStateAndMatchingCommit() {
        val current = SyncTile("Desktop", "", SyncStatus.CURRENT, "head", "")
        val copies = listOf(current, current.copy(commit = "old"))
        val runners = listOf(current, current.copy(status = SyncStatus.RUNNING))
        assertEquals(
            "Factory-Stand bestätigt: 2 von 4 Zielen",
            syncConfirmations("head", copies, runners),
        )
        assertNull(syncConfirmations("head", listOf(current), listOf(current)))
        assertNull(syncConfirmations("", copies, runners))
    }

    @Test
    fun disconnectedAndRetryingRunnersTakePriorityOverTemporaryConnectionWaits() {
        val report = CheckoutReport("waiting", "network", true, null)
        assertEquals(SyncStatus.CHECKOUT_OFFLINE, report.status(SyncStatus.RETRYING, false))
        assertEquals(SyncStatus.RETRYING, report.status(SyncStatus.RETRYING, true))
        assertEquals(SyncStatus.CONNECTION_WAITING, report.status(SyncStatus.RUNNING, true))
    }

    @Test
    fun localChangesAndAutomaticSubmissionHaveDifferentUrgency() {
        assertEquals(FactoryColors.AMBER, SyncStatus.LOCAL_CHANGES.color())
        assertEquals(FactoryColors.BLUE, SyncStatus.AUTO_SUBMIT.color())
        assertEquals(FactoryColors.PURPLE, SyncStatus.NEEDS_INPUT.color())
        assertEquals("Offline", SyncStatus.CHECKOUT_OFFLINE.runnerLabel())
    }

    @Test
    fun countdownUsesProvidedTimeWithoutRequests() {
        assertEquals("5:00", localCopyCountdown(301_000, 1_000))
        assertEquals("4:32", localCopyCountdown(301_000, 29_000))
        assertEquals("0:01", localCopyCountdown(301_000, 300_999))
        assertEquals("0:00", localCopyCountdown(301_000, 301_000))
        assertEquals("0:00", localCopyCountdown(301_000, 400_000))
    }
}
