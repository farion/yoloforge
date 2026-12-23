package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentHistoryProjectionTest {
    private fun command(id: String, previous: String? = null, state: String = "succeeded") =
        JSONObject().put("id", id).put("state", state).put("kind", "run_agent")
            .put("agent_spec", JSONObject().put("role", "implementer").apply {
                if (previous != null) put("continuation", JSONObject().put("root_command_id", previous).put("previous_command_id", previous))
            })

    @Test fun laterArchivesCannotMoveEarlierNativeMessagesIntoTheReworkRound() {
        val original = "00000000-0000-0000-0000-000000000001"
        val rework = "00000000-0000-0000-0000-000000000002"
        val commands = mapOf(original to command(original), rework to command(rework, original))
        val ids = listOf("msg_factory_" + original.replace("-", ""), "answer-first",
            "msg_factory_" + rework.replace("-", ""), "answer-second")
        val rows = ids.mapIndexed { n, id -> ConversationHistory.Message(rework,
            JSONObject().put("id", id).put("text", "Complete text $n").put("time", JSONObject().put("created", 100 - n)),
            n.toLong(), n.toLong()) }
        val owned = IntentHistoryProjection.ownedMessages(commands, rows)
        assertEquals(listOf(original, original, rework, rework), owned.map { it.source() })
        assertEquals(ids, owned.map { it.value().getString("id") })
        assertEquals(rows.map { it.value().toString() }, owned.map { it.value().toString() })
    }

    @Test fun oldContextPagesCannotResurrectCompletedAttempts() {
        val finished = command("run", state = "succeeded")
        val stale = command("run", state = "accepted")
        val merged = IntentHistoryProjection.mergeCommands(mapOf("run" to finished), listOf(stale))
        assertEquals("succeeded", merged.getValue("run").getString("state"))
    }
}
