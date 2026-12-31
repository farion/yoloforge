package dev.yoloforge.mobile

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "de")
class DeliveryRouteTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()

    @Test
    fun projectSubroutesReportTheirOwnFailuresInsteadOfSendingUsersToSettings() {
        val expected =
            mapOf(
                "merger/prompt" to
                    "Die Factory hat den Integrator-Prompt abgelehnt (Offline). Der Entwurf bleibt erhalten.",
                "merger/retry" to
                    "Die Factory hat die Integrator-Wiederholung abgelehnt (Offline).",
                "agents/engineer/reset" to
                    context.getString(R.string.engineer_reset_failed) + "Offline",
                "agents/runner/cleanup" to
                    "Alte Sessions konnten nicht zum Löschen eingereiht werden: Offline",
                "releases" to "Offline",
                "project-engineer" to "Offline",
            )
        for ((target, message) in expected) {
            val route = DeliveryRoute("POST", "/v1/projects/demo/$target")
            assertFalse(target, route.projectMutation)
            assertEquals(target, message, route.rejection(context, "Offline"))
        }
        val edit = DeliveryRoute("PATCH", "/v1/projects/demo")
        assertTrue(edit.projectMutation)
        assertEquals(
            "Öffne die Projekteinstellungen und prüfe den aktuellen Projektstatus.",
            edit.rejection(context, "Offline"),
        )
    }

    @Test
    fun directArchiveDeletionAndPromptFailuresGiveDifferentRecoveryInstructions() {
        val chat = "/v1/directs/one"
        assertEquals(
            "Chat-Archiv konnte nicht geändert werden: Offline",
            DeliveryRoute("POST", "$chat/archive").rejection(context, "Offline"),
        )
        assertEquals(
            "Chat konnte nicht gelöscht werden: Offline",
            DeliveryRoute("DELETE", chat).rejection(context, "Offline"),
        )
        assertEquals(
            "Prompt nicht gesendet: Offline. Der Entwurf bleibt erhalten.",
            DeliveryRoute("POST", "$chat/prompt").rejection(context, "Offline"),
        )
    }
}
