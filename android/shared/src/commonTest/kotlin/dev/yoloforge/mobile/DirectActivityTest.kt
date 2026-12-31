package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryColors.AMBER
import dev.yoloforge.mobile.FactoryColors.BLUE
import dev.yoloforge.mobile.FactoryColors.GREEN
import dev.yoloforge.mobile.FactoryColors.MUTED
import dev.yoloforge.mobile.FactoryColors.PURPLE
import dev.yoloforge.mobile.FactoryColors.RED
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse

class DirectActivityTest {
    @Test
    fun acceptedPromptDoesNotHideBlockersOrApproval() {
        for (blocked in
            listOf(
                DirectActivity("Bereit", false),
                DirectActivity("Deine Antwort erforderlich", false),
                DirectActivity("Freigabe erforderlich", false),
                DirectActivity("Warte auf Runner-Verbindung …", false),
                DirectActivity("Konkreter Fehler", false, true),
            )) {
            assertEquals(blocked, acceptedPromptActivity(blocked, true))
            assertFalse(blocked.working)
        }
        assertEquals(PURPLE, DirectActivity("Freigabe erforderlich", false).color())
        assertEquals(AMBER, DirectActivity("Warte auf Runner-Verbindung …", false).color())
    }

    @Test
    fun statusPillsDistinguishActivityWaitingInputAndErrors() {
        assertEquals(GREEN, pillColor("Bereit"))
        assertEquals(GREEN, pillColor("Abgeschlossen"))
        assertEquals(BLUE, pillColor("In Bearbeitung"))
        assertEquals(AMBER, pillColor("Wartet auf Runner"))
        assertEquals(PURPLE, pillColor("Wartet auf Abnahme"))
        assertEquals(RED, pillColor("Fehlgeschlagen"))
        assertEquals(MUTED, pillColor("Runner offline"))
        assertEquals(MUTED, pillColor("Abgebrochen"))
        assertEquals(PURPLE, pillColor("Wartet auf Eingabe"))
        assertEquals(PURPLE, pillColor("Eingabe nötig"))
    }

    @Test
    fun queuedFollowupRetainsOnlyCurrentTurnBlockers() {
        fun queued(kind: String) =
            queuedActivity("current_turn", "", false, kind, "timeout") {
                DirectActivity("Freigabe erforderlich", false)
            }
        assertEquals(DirectActivity("Antwort entsteht …", true), queued("finalizing"))
        assertEquals(DirectActivity("Freigabe erforderlich", false), queued("needs_input"))
        assertEquals(
            DirectActivity("Automatischer Wiederholungsversuch: timeout", false, true),
            queued("retry"),
        )
        assertEquals(DirectActivity("Session wird wiederhergestellt", true), queued("recovering"))
        for (older in listOf("idle", "failed", "working", "paused")) {
            assertEquals(DirectActivity("Antwort wird vorbereitet …", true), queued(older))
        }
    }
}
