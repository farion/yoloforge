package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals

class SyncDelayTest {
    @Test
    fun retryCountdownUsesOnlyTheReportedDeadline() {
        assertEquals("Neuer automatischer Versuch in 0:12 min.", syncRetryMessage(13000, 1000))
        assertEquals("Neuer automatischer Versuch in 0:01 min.", syncRetryMessage(13000, 12999))
        assertEquals(
            "Warte auf den geplanten automatischen Wiederholungsversuch.",
            syncRetryMessage(13000, 13000),
        )
    }
}
