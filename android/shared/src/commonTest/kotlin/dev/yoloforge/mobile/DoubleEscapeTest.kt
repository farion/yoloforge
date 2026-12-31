package dev.yoloforge.mobile

import kotlin.test.*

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

    @Test
    fun escapeIsPinnedToCommandAndRejectsClockRollbackAndTimeout() {
        val escape = DoubleEscape()
        assertFalse(escape.press("first", 10))
        assertFalse(escape.press("second", 11))
        assertTrue(escape.press("second", 12))
        assertFalse(escape.press("second", 13))
        assertFalse(escape.armed("second", 12))
        assertFalse(escape.press("second", 100))
        assertFalse(escape.armed("second", 2_100))
    }
}
