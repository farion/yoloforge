package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class SnapshotEventDecoderTest {
    @Test
    fun completeEventsArePublishedOnlyAfterBlankLineAndSupportMultilineData() {
        val decoder = SnapshotEventDecoder()
        assertNull(decoder.line(": heartbeat"))
        assertNull(decoder.line("id: 42"))
        assertNull(decoder.line("data: {"))
        assertNull(decoder.line("data:\"sequence\":42}"))
        assertEquals(42L, decoder.line(""))
        assertNull(decoder.line(""))
        assertNull(decoder.line("data: {\"sequence\":43}"))
        assertEquals(43L, decoder.line(""))
    }

    @Test
    fun unfinishedOrMalformedPayloadIsNeverPublishedAsAValidSequence() {
        val decoder = SnapshotEventDecoder()
        decoder.line("data: {\"sequence\":")
        assertThrows(org.json.JSONException::class.java) { decoder.line("") }
        val reconnected = SnapshotEventDecoder()
        reconnected.line("data: {\"sequence\":44}")
        assertEquals(44L, reconnected.line(""))
    }
}
