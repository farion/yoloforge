package dev.yoloforge.mobile;

import org.junit.Test;
import static org.junit.Assert.*;

public class OverviewDismissalsTest {
    @Test public void clickHidesImmediatelyAndSuccessNeverRestoresTheCard() {
        var state = new OverviewDismissals();
        state.begin("factory:intent");
        assertTrue(state.hidden("factory:intent"));
        state.succeeded("factory:intent");
        assertTrue(state.hidden("factory:intent"));
        assertFalse(state.takeReturn("factory:intent"));
        assertNull(state.error("factory:intent"));
        assertFalse(state.hidden("other-factory:intent"));
    }

    @Test public void failureReturnsOnceWithItsErrorAndDoesNotRestartOnRepeatedDeliveryFailure() {
        var state = new OverviewDismissals();
        state.begin("intent");
        state.failed("intent", "Connection failed");
        assertFalse(state.hidden("intent"));
        assertTrue(state.takeReturn("intent"));
        assertEquals("Connection failed", state.error("intent"));
        state.failed("intent", "Still offline");
        assertFalse(state.takeReturn("intent"));
        assertEquals("Still offline", state.error("intent"));
    }

    @Test public void successfulAutomaticRetryRemovesTheRestoredCardAndItsError() {
        var state = new OverviewDismissals();
        state.begin("intent");
        state.failed("intent", "Connection failed");
        state.succeeded("intent");
        assertTrue(state.hidden("intent"));
        assertFalse(state.takeReturn("intent"));
        assertNull(state.error("intent"));
    }
}
