package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test


class DoubleEscapeTest {
    @Test
    fun twoPressesInterruptOnce() {
        val keys = DoubleEscape()
        assertFalse(keys.press("run", 0))
        assertTrue(keys.armed("run", 1500))
        assertTrue(keys.press("run", 1999))
        assertFalse(keys.press("run", 2100))
        assertTrue(keys.press("run", 3900))
    }

    @Test
    fun timeoutResetAndExecutionChangeDoNotInterrupt() {
        val keys = DoubleEscape()
        assertFalse(keys.press("run", 0))
        assertFalse(keys.armed("run", 2000))
        assertFalse(keys.press("run", 2000))
        keys.reset()
        assertFalse(keys.press("run", 1100))
        assertFalse(keys.press("other", 1200))
        assertTrue(keys.press("other", 1300))
    }
}

