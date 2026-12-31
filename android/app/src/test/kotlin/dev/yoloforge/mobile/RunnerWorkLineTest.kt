package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class RunnerWorkLineTest {
    @Test
    fun readAndDeliveryNoticesKeepTheirOwnCompleteTechnicalDetails() {
        val reads = listOf("read failed", "read retry")
        val delivery = listOf("delivery failed", "delivery retry")
        val read = RunnerWorkLine.from(Infrastructure.OPENCODE_READ_NOTICE, delivery, reads)
        val pending =
            RunnerWorkLine.from(
                Infrastructure.RESULT_DELIVERY_PENDING + "\nDetails",
                delivery,
                reads,
            )
        assertEquals("read failed\nread retry", read.details)
        assertEquals("delivery failed\ndelivery retry", pending.details)
        assertEquals(FactoryStyle.AMBER, read.color)
        assertEquals(FactoryStyle.AMBER, pending.color)
    }

    @Test
    fun failureWarningAndOrdinaryWorkKeepDistinctColorsAndLiteralText() {
        val failure = RunnerWorkLine.from("Fehlerhaft · **literal**", emptyList(), emptyList())
        val warning =
            RunnerWorkLine.from(
                "Automatischer Wiederholungsversuch folgt.",
                emptyList(),
                emptyList(),
            )
        val ordinary = RunnerWorkLine.from("  arbitrary\nwork  ", emptyList(), emptyList())
        assertEquals(FactoryStyle.RED, failure.color)
        assertEquals(FactoryStyle.AMBER, warning.color)
        assertEquals(FactoryStyle.TEXT, ordinary.color)
        assertEquals("  arbitrary\nwork  ", ordinary.text)
        assertNull(ordinary.details)
        assertNull(failure.details)
    }
}
