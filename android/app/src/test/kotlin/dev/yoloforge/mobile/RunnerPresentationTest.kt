package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class RunnerPresentationTest {
    private val connections = RunnerConnections()
    private val runner = JSONObject().put("id", "r").put("name", "Laptop")
    private val snapshot = JSONObject().put("runners", JSONArray().put(runner))
    private val flow = IntentFlow(snapshot)

    private fun presence(state: String) {
        connections.update(
            snapshot.put("runners", JSONArray().put(runner.put("connection", state)))
        )
    }

    @Test
    fun mountedIntentTracksPresenceAndRestoresCurrentDeadlineColor() {
        val ticket =
            JSONObject()
                .put("requested_runner", "r")
                .put("status", "waiting_runner")
                .put("state_changed_unix_ms", 1000L)
        val binding = connections.intent(flow, ticket)
        presence("online")
        assertEquals(FactoryStyle.BLUE, binding.color(FactoryStyle.BLUE))
        presence("unreachable")
        assertEquals("Laptop (offline) · Model", binding.details("Laptop · Model"))
        assertEquals(FactoryStyle.MUTED, binding.color(FactoryStyle.BLUE))
        assertEquals(FactoryStyle.MUTED, binding.color(FactoryStyle.AMBER))
        presence("online")
        assertEquals(FactoryStyle.AMBER, binding.color(FactoryStyle.AMBER))
        assertEquals("Laptop", binding.details("Laptop"))
        assertEquals(1000L, ticket.getLong("state_changed_unix_ms"))
        presence("unreachable")
        for (state in listOf("done", "cancelled", "accepted", "draft")) {
            assertFalse(state, connections.intent(flow, ticket.put("status", state)).offline())
        }
    }

    @Test
    fun chatKeepsStatusAndMarksRunnerOnceExceptWhenFinishedOrArchived() {
        val direct = JSONObject().put("state", "open")
        val run = JSONObject().put("runner_id", "r")
        for (color in listOf(FactoryStyle.PURPLE, FactoryStyle.BLUE, FactoryStyle.RED)) {
            val chat = connections.chat(flow, direct, run, color)
            presence("unreachable")
            assertEquals(FactoryStyle.MUTED, chat.color(color))
            assertEquals("Bereit", chat.label("Bereit"))
            assertEquals("Wartet: Laptop (offline)", chat.label("Wartet: Laptop"))
            assertEquals("Model", chat.details("Model", "Wartet: Laptop"))
            presence("online")
            assertEquals(color, chat.color(color))
            assertEquals("Wartet: Laptop", chat.label("Wartet: Laptop"))
        }
        presence("unreachable")
        assertFalse(connections.chat(flow, direct, run, FactoryStyle.GREEN).offline())
        assertFalse(
            connections.chat(flow, direct.put("state", "archived"), run, FactoryStyle.RED).offline()
        )
    }
}
