package dev.yoloforge.mobile

import org.json.JSONObject
import org.json.JSONArray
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

    @Test fun contextRefreshUpdatesRecoveryAndClearsResolvedProblems() {
        val intent = JSONObject().put("id", "intent").put("revision", 2)
        val problem = JSONObject().put("ticket_id", "intent").put("reason", "workspace fixture failed")
        val snapshot = JSONObject().put("tickets", JSONArray().put(intent))
            .put("intent_problems", JSONArray().put(problem))
            .put("commands", JSONArray().put(command("run", state = "succeeded")))
        val context = JSONObject().put("intent", JSONObject(intent.toString()).put("revision", 3))
            .put("commands", JSONArray().put(command("run", state = "accepted")))
        val resolved = IntentHistoryProjection.applyContext(snapshot, context)
        assertEquals(0, resolved.getJSONArray("intent_problems").length())
        assertEquals("succeeded", resolved.getJSONArray("commands").getJSONObject(0).getString("state"))
        assertEquals(3L, resolved.getJSONArray("tickets").getJSONObject(0).getLong("revision"))
        context.put("intent", JSONObject(intent.toString()).put("revision", 4)).put("problem", problem)
        val failed = IntentHistoryProjection.applyContext(resolved, context)
        assertEquals("workspace fixture failed", failed.getJSONArray("intent_problems").getJSONObject(0).getString("reason"))
        assertEquals("The original snapshot remains immutable", 1, snapshot.getJSONArray("intent_problems").length())
    }

    @Test fun delayedContextCannotRestoreAProblemThatWasAlreadyResolved() {
        val current = JSONObject().put("id", "intent").put("revision", 10)
        val snapshot = JSONObject().put("tickets", JSONArray().put(current)).put("intent_problems", JSONArray())
        val context = JSONObject().put("intent", JSONObject().put("id", "intent").put("revision", 9))
            .put("problem", JSONObject().put("ticket_id", "intent").put("reason", "obsolete failure"))
        val merged = IntentHistoryProjection.applyContext(snapshot, context)
        assertEquals(10L, merged.getJSONArray("tickets").getJSONObject(0).getLong("revision"))
        assertEquals(0, merged.getJSONArray("intent_problems").length())
    }

    @Test fun compactPhaseRefreshKeepsTheFullHistoricalExecutionOutput() {
        val full = command("run").put("result", JSONObject().put("git_summary", "Complete Git output"))
        val header = command("run")
        val merged = IntentHistoryProjection.mergeCommands(mapOf("run" to full), listOf(header))
        assertEquals("Complete Git output", merged.getValue("run").getJSONObject("result").getString("git_summary"))
        assertFalse("Do not change the original metadata page", header.has("result"))
    }
}
