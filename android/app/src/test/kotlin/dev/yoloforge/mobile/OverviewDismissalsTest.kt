package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test


class OverviewDismissalsTest {
    @Test
    fun clickHidesImmediatelyAndSuccessNeverRestoresTheCard() {
        val state = OverviewDismissals()
        state.begin("factory:intent")
        assertTrue(state.hidden("factory:intent"))
        state.succeeded("factory:intent")
        assertTrue(state.hidden("factory:intent"))
        assertFalse(state.takeReturn("factory:intent"))
        assertNull(state.error("factory:intent"))
        assertFalse(state.hidden("other-factory:intent"))
    }

    @Test
    fun failureReturnsOnceWithItsErrorAndDoesNotRestartOnRepeatedDeliveryFailure() {
        val state = OverviewDismissals()
        state.begin("intent")
        state.failed("intent", "Connection failed")
        assertFalse(state.hidden("intent"))
        assertTrue(state.takeReturn("intent"))
        assertEquals("Connection failed", state.error("intent"))
        state.failed("intent", "Still offline")
        assertFalse(state.takeReturn("intent"))
        assertEquals("Still offline", state.error("intent"))
    }

    @Test
    fun successfulAutomaticRetryRemovesTheRestoredCardAndItsError() {
        val state = OverviewDismissals()
        state.begin("intent")
        state.failed("intent", "Connection failed")
        state.succeeded("intent")
        assertTrue(state.hidden("intent"))
        assertFalse(state.takeReturn("intent"))
        assertNull(state.error("intent"))
    }
}

