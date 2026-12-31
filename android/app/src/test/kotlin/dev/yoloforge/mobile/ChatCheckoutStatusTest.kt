package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ChatCheckoutStatusTest {
    @Test
    fun onlyServerReceiptsCanShowLocalAvailability() {
        assertNull(ChatCheckoutBadge.from(JSONObject("""{"state":"succeeded"}""")))
        val running =
            ChatCheckoutBadge.from(JSONObject("""{"checkout_sync":{"state":"running"}}"""))!!
        assertEquals(FactoryStyle.BLUE, running.color)
        assertEquals("Synchronisierung läuft", running.label)
        val local =
            ChatCheckoutBadge.from(JSONObject("""{"checkout_sync":{"state":"available"}}"""))!!
        assertEquals(FactoryStyle.GREEN, local.color)
        assertEquals("Lokal verfügbar", local.label)
    }

    @Test
    fun failurePreservesConcreteCauseAndDoesNotMeanAgentWork() {
        val failed =
            ChatCheckoutBadge.from(
                JSONObject(
                    """{"checkout_sync":{"state":"failed","error":"Git: Zugriff verweigert"}}"""
                )
            )!!
        assertEquals(FactoryStyle.RED, failed.color)
        assertTrue(failed.label.contains("Git: Zugriff verweigert"))
        assertFalse(ConversationActivityState(checkoutSync = failed).working)
    }
}
