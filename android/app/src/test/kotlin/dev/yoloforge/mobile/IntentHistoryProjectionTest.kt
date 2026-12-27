package dev.yoloforge.mobile

import org.json.JSONObject
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test

class IntentHistoryProjectionTest {
    @Test fun olderRoleBoundariesDoNotDependOnTheLoadedArchiveWindow() {
        val commands = listOf(command("orchestrator").put("created_unix_ms", 100),
            command("implementer").put("created_unix_ms", 200), command("reviewer").put("created_unix_ms", 300))
        val sections = IntentHistoryProjection.sections(commands)
        assertEquals(listOf("intent-section/orchestrator", "intent-section/implementer", "intent-section/reviewer"),
            sections.map { it.key })
        assertEquals(commands, sections.map { it.command })
        assertEquals(3, sections.map { it.key }.distinct().size)
    }

    @Test fun delayedCompletionRemainsAfterTheNextRoleStarts() {
        val first = command("orchestrator").put("created_unix_ms", 100)
        val second = command("implementer").put("created_unix_ms", 200)
        val native = listOf(message("orchestrator", "routing", 110),
            message("implementer", "working", 210), message("implementer", "answer", 300))
        val facts = listOf(
            IntentHistoryProjection.Fact(100, 0, 0, "orchestrator-start", command = first),
            IntentHistoryProjection.Fact(200, 0, 1, "implementer-start", command = second),
            IntentHistoryProjection.Fact(250, 1, 2, "orchestrator-completed", source = "orchestrator"))
        val rows = IntentHistoryProjection.merge(native, facts)
        assertEquals(listOf("orchestrator-start", "routing", "implementer-start", "working",
            "orchestrator-completed", "answer"), rows.map { it.native?.value()?.optString("id") ?: it.fact!!.key })
        assertEquals(native, rows.mapNotNull { it.native })
    }

    @Test fun implementerStatusRetainsItsRoleAndOriginalEventText() {
        val event = JSONObject().put("command_id", "run").put("message", "Bearbeitung abgeschlossen")
        val commands = mapOf("run" to command("run"))
        assertEquals("Implementer · Bearbeitung abgeschlossen", intentHistoryEventMessage(event, commands))
        assertEquals("Bearbeitung abgeschlossen", event.getString("message"))
        assertEquals("Bearbeitung abgeschlossen", intentHistoryEventMessage(event, emptyMap()))
    }

    private fun message(source: String, id: String, at: Long) = ConversationHistory.Message(source,
        JSONObject().put("id", id).put("time", JSONObject().put("created", at)), at, at)

    @Test fun externalFactsUseNumericSequencesAndNeverSortNativeClocks() {
        val first = command("a").put("created_unix_ms", 0)
        val second = command("b").put("created_unix_ms", 0)
        val native = listOf(message("a", "a1", 100), message("a", "a2", 300),
            message("b", "b1", 200), message("b", "b2", 500))
        val facts = listOf(
            IntentHistoryProjection.Fact(0, 0, 1, "header-a", command = first),
            IntentHistoryProjection.Fact(0, 0, 2, "header-b", command = second),
            IntentHistoryProjection.Fact(250, 1, 10, "event-10", source = "a"),
            IntentHistoryProjection.Fact(250, 1, 2, "event-2", source = "a"))
        val result = IntentHistoryProjection.merge(native, facts)
        assertEquals(listOf("header-a", "a1", "event-2", "event-10", "a2", "header-b", "b1", "b2"),
            result.map { it.native?.value()?.optString("id") ?: it.fact!!.key })
        assertEquals(native, result.mapNotNull { it.native })
        val prepended = listOf(message("a", "older", 50)) + native
        assertEquals(native, IntentHistoryProjection.merge(prepended, facts).mapNotNull { it.native }.drop(1))
    }

    @Test fun acceptedInputOccupiesTheNativeReplacementGapBeforeItsAnswer() {
        val native = listOf(message("run", "before", 100), message("run", "answer", 300))
        val input = IntentHistoryProjection.Fact(200, 2, 1, "input", source = "run")
        val projected = IntentHistoryProjection.merge(native, listOf(input))
        assertEquals(listOf("before", "input", "answer"), projected.map { it.native?.value()?.optString("id") ?: it.fact!!.key })
        val archived = listOf(native[0], message("run", "input", 200), native[1])
        assertEquals(listOf("before", "input", "answer"),
            IntentHistoryProjection.merge(archived, emptyList()).map { it.native!!.value().optString("id") })
    }

    @Test fun deterministicResultUsesTerminalEventNotDispatchOrLaterValidation() {
        val run = command("run").put("created_unix_ms", 100)
        fun event(sequence: Int, at: Int, level: String) = JSONObject().put("command_id", "run")
            .put("sequence", sequence).put("created_unix_ms", at).put("level", level)
        assertEquals(300L, IntentHistoryProjection.completionTime(listOf(event(1, 100, "info"),
            event(3, 500, "success"), event(2, 300, "success")), run))
    }

    @Test fun nativeParentAnchorsInputEvenWhenAnswerClockPrecedesAcceptance() {
        val request = "00000000-0000-0000-0000-000000000001"
        val answer = message("run", "answer", 100)
        answer.value().put("parentID", IntentHistoryProjection.inputMessageId(request))
        val input = IntentHistoryProjection.Fact(200, 2, 1, "input",
            entry = JSONObject().put("request_id", request), source = "run")
        val rows = IntentHistoryProjection.merge(listOf(message("run", "before", 50), answer), listOf(input))
        assertEquals(listOf("before", "input", "answer"), rows.map { it.native?.value()?.optString("id") ?: it.fact!!.key })
    }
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

    @Test fun footerAndCurrentStepUseTheLatestContinuationNotTheOriginalAssignedCommand() {
        val original = command("original").put("created_unix_ms", 100)
        val continued = command("continued", "original", "accepted").put("created_unix_ms", 200)
        val unrelated = command("unrelated").put("created_unix_ms", 300)
        assertSame(continued, IntentHistoryProjection.currentCommand(
            mapOf("original" to original, "continued" to continued, "unrelated" to unrelated), original))
    }

    @Test fun contextRefreshUpdatesRecoveryAndClearsResolvedProblems() {
        val intent = JSONObject().put("id", "intent").put("revision", 2)
        val problem = JSONObject().put("ticket_id", "intent").put("reason", "workspace fixture failed")
        val snapshot = JSONObject().put("intent_problems", JSONArray().put(problem))
            .put("commands", JSONArray().put(command("run", state = "succeeded")))
        val context = JSONObject().put("intent", JSONObject(intent.toString()).put("revision", 3))
            .put("commands", JSONArray().put(command("run", state = "accepted")))
        val resolved = IntentHistoryProjection.applyContext(snapshot, context, intent)
        assertEquals(0, resolved.getJSONArray("intent_problems").length())
        assertEquals("succeeded", resolved.getJSONArray("commands").getJSONObject(0).getString("state"))
        assertEquals(3L, resolved.getJSONObject("_intent_context").getJSONObject("intent").getLong("revision"))
        assertFalse("History context must not rebuild a snapshot ticket table", resolved.has("tickets"))
        context.put("intent", JSONObject(intent.toString()).put("revision", 4)).put("problem", problem)
        val failed = IntentHistoryProjection.applyContext(resolved, context,
            resolved.getJSONObject("_intent_context").getJSONObject("intent"))
        assertEquals("workspace fixture failed", failed.getJSONArray("intent_problems").getJSONObject(0).getString("reason"))
        assertEquals("The original snapshot remains immutable", 1, snapshot.getJSONArray("intent_problems").length())
    }

    @Test fun delayedContextCannotRestoreAProblemThatWasAlreadyResolved() {
        val current = JSONObject().put("id", "intent").put("revision", 10)
        val snapshot = JSONObject().put("intent_problems", JSONArray())
        val context = JSONObject().put("intent", JSONObject().put("id", "intent").put("revision", 9))
            .put("problem", JSONObject().put("ticket_id", "intent").put("reason", "obsolete failure"))
        val merged = IntentHistoryProjection.applyContext(snapshot, context, current)
        assertEquals(10L, current.getLong("revision"))
        assertFalse(merged.has("tickets"))
        assertEquals(0, merged.getJSONArray("intent_problems").length())
    }

    @Test fun compactPhaseRefreshKeepsTheFullHistoricalExecutionOutput() {
        val full = command("run").put("result", JSONObject().put("git_summary", "Complete Git output"))
        val header = command("run")
        val merged = IntentHistoryProjection.mergeCommands(mapOf("run" to full), listOf(header))
        assertEquals("Complete Git output", merged.getValue("run").getJSONObject("result").getString("git_summary"))
        assertFalse("Do not change the original metadata page", header.has("result"))
    }

    @Test fun savedNativeFormsStayAnswerableAcrossIntentPhasesAndKeepTheirIdentity() {
        fun question(id: String, command: String, state: String = "pending") = JSONObject()
            .put("id", id).put("command_id", command).put("state", state).put("revision", 7)
            .put("external", JSONObject().put("kind", "form").put("external_id", "form-$id")
                .put("payload", JSONObject("""{"title":"Questions","metadata":{"kind":"question"},"fields":[
                    {"key":"q0","title":"Choose","type":"string","required":true,
                    "options":[{"value":"safe","label":"Safe approach"}]}
                ]}""")))
        val saved = question("native-question", "review-run")
        val queued = question("queued-question", "implementer-run", "answer_queued")
        val closed = question("closed-question", "review-run", "answered")
        val unrelated = question("other-intent", "other-run")
        val selected = IntentHistoryProjection.replyQuestions(setOf("review-run", "implementer-run"),
            listOf(saved, queued, closed, unrelated))
        assertEquals(listOf("native-question", "queued-question"), selected.map { it.getString("id") })
        val reply = OpenCodeQuestion.Reply(requireNotNull(OpenCodeQuestion.from(selected.first())), null)
        assertFalse(reply.ready())
        reply.choices.single().select("safe")
        assertTrue(reply.ready())
        assertEquals("""{"q0":"safe"}""", reply.answer().toString())
        assertEquals("native-question", reply.question.id())
        val restored = OpenCodeQuestion.Reply(requireNotNull(OpenCodeQuestion.from(saved)), reply.draft())
        assertEquals(reply.answer().toString(), restored.answer().toString())
    }
}
