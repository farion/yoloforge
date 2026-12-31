package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class ActivityHeaderActionsTest {
    @Test
    fun loginNeverExposesAuthenticatedHeaderActions() {
        assertEquals(
            ActivityHeaderActions(false, false, false),
            ActivityHeaderActions.forScreen("Anmeldung", true, true, false),
        )
        assertFalse(
            ActivityHeaderActions.forScreen("Willkommen bei YoloForge", false, false, false)
                .navigation
        )
    }

    @Test
    fun chatCreationAndSyncRefreshRemainProjectAndCapabilityDependent() {
        assertTrue(ActivityHeaderActions.forScreen("Chats", true, true, false).createChat)
        assertFalse(ActivityHeaderActions.forScreen("Chats", true, false, false).createChat)
        assertTrue(ActivityHeaderActions.forScreen("Intents", true, true, false).createIntent)
        assertFalse(ActivityHeaderActions.forScreen("Intents", true, false, false).createIntent)
        assertFalse(ActivityHeaderActions.forScreen("Chats", true, true, false).createIntent)
        assertFalse(ActivityHeaderActions.forScreen("Intents", true, true, false).createChat)
        assertFalse(ActivityHeaderActions.forScreen("Synchronisierung", true, true, true).refresh)
        assertTrue(ActivityHeaderActions.forScreen("Synchronisierung", true, true, false).refresh)
    }
}
