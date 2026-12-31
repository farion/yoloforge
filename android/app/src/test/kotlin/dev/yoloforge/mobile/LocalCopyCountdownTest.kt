package dev.yoloforge.mobile

import org.junit.Assert.assertEquals
import org.junit.Test

class LocalCopyCountdownTest {
    @Test
    fun countdownUsesProvidedTimeWithoutRequests() {
        assertEquals("5:00", localCopyCountdown(301_000, 1_000))
        assertEquals("4:32", localCopyCountdown(301_000, 29_000))
        assertEquals("0:01", localCopyCountdown(301_000, 300_999))
        assertEquals("0:00", localCopyCountdown(301_000, 301_000))
        assertEquals("0:00", localCopyCountdown(301_000, 400_000))
    }
}
