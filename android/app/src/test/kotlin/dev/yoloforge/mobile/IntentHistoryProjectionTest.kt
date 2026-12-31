package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentHistoryProjectionTest {
    @Test
    fun provisionalPromptsUseEveryIntentAndNativeSessionSendRoute() {
        val commands = listOf(JSONObject().put("id", "run").put("agent_spec", JSONObject()))
        for (path in
            listOf(
                "/v1/tasks/intent/inputs",
                "/v1/tasks/intent/implementation-prompt",
                "/v1/tasks/intent/discussion-prompt",
                "/v1/commands/run/manual-prompt",
                "/v1/commands/run/idle/manual-prompt",
                "/v1/commands/run/queued-prompt",
                "/v1/commands/run/prompt",
            )) {
            assertTrue(path, IntentHistoryProjection.promptTarget(path, "intent", commands))
        }
        assertFalse(
            IntentHistoryProjection.promptTarget("/v1/tasks/other/inputs", "intent", commands)
        )
        assertFalse(
            IntentHistoryProjection.promptTarget(
                "/v1/commands/other/manual-prompt",
                "intent",
                commands,
            )
        )
    }

    @Test
    fun yolo780ContinuationFollowsReviewAndKeepsNativeOrderAndFullContent() {
        val first = command("first").put("created_unix_ms", 100)
        val review = command("review").put("created_unix_ms", 200)
        val next =
            command("next")
                .put("created_unix_ms", 300)
                .put(
                    "agent_spec",
                    JSONObject()
                        .put(
                            "continuation",
                            JSONObject()
                                .put("root_command_id", "first")
                                .put("previous_command_id", "first"),
                        ),
                )
        val commands = listOf(first, review, next).associateBy { it.getString("id") }
        val native =
            listOf(
                message("next", "msg_factory_first", 900),
                message("next", "risk-answer", 800),
                message("next", "msg_factory_next", 700),
                message("next", "architecture-approved", 600),
                message("next", "implementation-tools", 500),
                message("review", "msg_factory_review", 400),
                message("review", "review-rework", 300),
            )
        val contents = native.associate { it.value.getString("id") to it.value.toString() }
        val owned = IntentHistoryProjection.ownedMessages(commands, native)
        assertEquals(
            listOf("first", "first", "review", "review", "next", "next", "next"),
            owned.map { it.source },
        )
        assertEquals(
            listOf(
                "msg_factory_first",
                "risk-answer",
                "msg_factory_review",
                "review-rework",
                "msg_factory_next",
                "architecture-approved",
                "implementation-tools",
            ),
            owned.map { it.value.getString("id") },
        )
        assertEquals(contents, owned.associate { it.value.getString("id") to it.value.toString() })
        val rows =
            IntentHistoryProjection.merge(
                owned,
                IntentHistoryProjection.sections(listOf(first, review, next)),
            )
        val labels = rows.map { it.native?.value?.getString("id") ?: it.fact!!.key }
        assertTrue(labels.indexOf("review-rework") < labels.indexOf("intent-section/next"))
        assertTrue(labels.indexOf("intent-section/next") < labels.indexOf("architecture-approved"))
        assertEquals(10, labels.size)
    }

    @Test
    fun factGapsRespectCompletionWithoutReorderingNativePositionsOrUnfinishedResponses() {
        val cases =
            listOf(
                """{"type":"assistant","time":{"created":100,"completed":300}}""" to true,
                """{"info":{"role":"assistant","time":{"created":100,"completed":300}}}""" to true,
                """{"type":"assistant","time":{"created":100}}""" to false,
                """{"type":"assistant","time":{"created":100,"completed":0}}""" to false,
                """{"type":"user","time":{"created":100,"completed":300}}""" to false,
            )
        for ((json, complete) in cases) {
            val value = JSONObject(json).put("id", "answer")
            val native =
                listOf(
                    ConversationHistory.Message("run", value, 1, 1),
                    message("run", "earlier-clock", 50),
                )
            val result =
                IntentHistoryProjection.merge(
                    native,
                    listOf(IntentHistoryProjection.Fact(200, 1, 1, "event", source = "run")),
                )
            assertEquals(
                if (complete) listOf("event", "answer", "earlier-clock")
                else listOf("answer", "earlier-clock", "event"),
                result.map { it.native?.value?.optString("id") ?: it.fact!!.key },
            )
            assertEquals(native, result.mapNotNull { it.native })
        }
    }

    @Test
    fun delayedReviewerStartPrecedesTheReviewResult() {
        val run = command("reviewer").put("created_unix_ms", 50)
        val start = JSONObject().put("command_state", "accepted")
        val facts =
            IntentHistoryProjection.sections(listOf(run)) +
                listOf(
                    IntentHistoryProjection.Fact(
                        500,
                        1,
                        1,
                        "review-start",
                        entry = start,
                        source = "reviewer",
                    ),
                    IntentHistoryProjection.Fact(600, 1, 2, "rework-queued", source = "reviewer"),
                )
        val rows =
            IntentHistoryProjection.merge(
                listOf(message("reviewer", "prompt", 100), message("reviewer", "rework", 200)),
                facts,
            )
        assertEquals(
            listOf("intent-section/reviewer", "review-start", "prompt", "rework", "rework-queued"),
            rows.map { it.native?.value?.optString("id") ?: it.fact!!.key },
        )
    }

    @Test
    fun reviewCompletionUsesTheNativeFooterWithoutChangingTheArchive() {
        val reply = message("reviewer", "review", 100)
        reply.value
            .put("type", "assistant")
            .put("text", "Nacharbeit erforderlich")
            .put("finish", "stop")
            .put("model", JSONObject().put("id", "review-model"))
            .getJSONObject("time")
            .put("completed", 200)
        val entry = JSONObject().put("command_state", "succeeded")
        val completed =
            IntentHistoryProjection.Fact(300, 1, 1, "completed", entry = entry, source = "reviewer")
        val queued = IntentHistoryProjection.Fact(400, 1, 2, "rework-queued", source = "reviewer")
        val rows = IntentHistoryProjection.merge(listOf(reply), listOf(completed, queued))
        assertEquals(
            listOf("review", "rework-queued"),
            rows.map { it.native?.value?.optString("id") ?: it.fact!!.key },
        )
        val marker = rows.first().native!!.value.getJSONObject("_factory_turn_marker")
        assertEquals("succeeded", TranscriptFooterProjection.turnOutcome(marker))
        assertFalse(reply.value.has("_factory_turn_marker"))
        assertSame(
            reply.value.getJSONObject("model"),
            rows.first().native!!.value.getJSONObject("model"),
        )
        assertEquals("Nacharbeit erforderlich", rows.first().native!!.value.getString("text"))
        assertEquals(
            listOf(completed),
            IntentHistoryProjection.merge(emptyList(), listOf(completed)).mapNotNull { it.fact },
        )
        val idle = message("reviewer", "native-idle", 250)
        idle.value.put("type", "idle").put("outcome", "succeeded")
        val withIdle = IntentHistoryProjection.merge(listOf(reply, idle), listOf(completed))
        assertEquals(listOf(reply, idle), withIdle.mapNotNull { it.native })
        assertFalse(
            "The native idle must retain ownership of the footer marker",
            withIdle.first().native!!.value.has("_factory_turn_marker"),
        )
    }

    @Test
    fun yolo739PlacesReviewActivityBeforeTheCompletedApproval() {
        val answer = message("reviewer", "approval", 1798291523722)
        answer.value.put("type", "assistant").getJSONObject("time").put("completed", 1798291526356)
        val original = answer.value.toString()
        val facts =
            listOf(
                    645357L to 1798291524001L,
                    645361L to 1798291524931L,
                    645376L to 1798291528684L,
                    645381L to 1798291529362L,
                )
                .map { (sequence, at) ->
                    IntentHistoryProjection.Fact(
                        at,
                        1,
                        sequence,
                        "event/$sequence",
                        entry = JSONObject().put("command_id", "reviewer"),
                        source = "reviewer",
                    )
                }
        val rows =
            IntentHistoryProjection.merge(
                listOf(message("reviewer", "prompt", 1798291523702), answer),
                facts,
            )
        assertEquals(
            listOf(
                "prompt",
                "event/645357",
                "event/645361",
                "approval",
                "event/645376",
                "event/645381",
            ),
            rows.map { it.native?.value?.optString("id") ?: it.fact!!.key },
        )
        assertEquals(original, answer.value.toString())
    }

    @Test
    fun olderRoleBoundariesDoNotDependOnTheLoadedArchiveWindow() {
        val commands =
            listOf(
                command("orchestrator").put("created_unix_ms", 100),
                command("implementer").put("created_unix_ms", 200),
                command("reviewer").put("created_unix_ms", 300),
            )
        val sections = IntentHistoryProjection.sections(commands)
        assertEquals(
            listOf(
                "intent-section/orchestrator",
                "intent-section/implementer",
                "intent-section/reviewer",
            ),
            sections.map { it.key },
        )
        assertEquals(commands, sections.map { it.command })
        assertEquals(3, sections.map { it.key }.distinct().size)
    }

    @Test
    fun delayedCompletionRemainsAfterTheNextRoleStarts() {
        val first = command("orchestrator").put("created_unix_ms", 100)
        val second = command("implementer").put("created_unix_ms", 200)
        val native =
            listOf(
                message("orchestrator", "routing", 110),
                message("implementer", "working", 210),
                message("implementer", "answer", 300),
            )
        val facts =
            listOf(
                IntentHistoryProjection.Fact(100, 0, 0, "orchestrator-start", command = first),
                IntentHistoryProjection.Fact(200, 0, 1, "implementer-start", command = second),
                IntentHistoryProjection.Fact(
                    250,
                    1,
                    2,
                    "orchestrator-completed",
                    source = "orchestrator",
                ),
            )
        val rows = IntentHistoryProjection.merge(native, facts)
        assertEquals(
            listOf(
                "orchestrator-start",
                "routing",
                "implementer-start",
                "working",
                "orchestrator-completed",
                "answer",
            ),
            rows.map { it.native?.value?.optString("id") ?: it.fact!!.key },
        )
        assertEquals(native, rows.mapNotNull { it.native })
    }

    @Test
    fun implementerStatusRetainsItsRoleAndOriginalEventText() {
        val event =
            JSONObject().put("command_id", "run").put("message", "Bearbeitung abgeschlossen")
        val commands = mapOf("run" to command("run"))
        assertEquals(
            "Implementer · Bearbeitung abgeschlossen",
            intentHistoryEventMessage(event, commands),
        )
        assertEquals("Bearbeitung abgeschlossen", event.getString("message"))
        assertEquals("Bearbeitung abgeschlossen", intentHistoryEventMessage(event, emptyMap()))
    }

    private fun message(source: String, id: String, at: Long) =
        ConversationHistory.Message(
            source,
            JSONObject().put("id", id).put("time", JSONObject().put("created", at)),
            at,
            at,
        )

    @Test
    fun externalFactsUseNumericSequencesAndNeverSortNativeClocks() {
        val first = command("a").put("created_unix_ms", 0)
        val second = command("b").put("created_unix_ms", 0)
        val native =
            listOf(
                message("a", "a1", 100),
                message("a", "a2", 300),
                message("b", "b1", 200),
                message("b", "b2", 500),
            )
        val facts =
            listOf(
                IntentHistoryProjection.Fact(0, 0, 1, "header-a", command = first),
                IntentHistoryProjection.Fact(0, 0, 2, "header-b", command = second),
                IntentHistoryProjection.Fact(250, 1, 10, "event-10", source = "a"),
                IntentHistoryProjection.Fact(250, 1, 2, "event-2", source = "a"),
            )
        val result = IntentHistoryProjection.merge(native, facts)
        assertEquals(
            listOf("header-a", "a1", "event-2", "event-10", "a2", "header-b", "b1", "b2"),
            result.map { it.native?.value?.optString("id") ?: it.fact!!.key },
        )
        assertEquals(native, result.mapNotNull { it.native })
        val prepended = listOf(message("a", "older", 50)) + native
        assertEquals(
            native,
            IntentHistoryProjection.merge(prepended, facts).mapNotNull { it.native }.drop(1),
        )
    }

    @Test
    fun acceptedInputOccupiesTheNativeReplacementGapBeforeItsAnswer() {
        val native = listOf(message("run", "before", 100), message("run", "answer", 300))
        val input = IntentHistoryProjection.Fact(200, 2, 1, "input", source = "run")
        val projected = IntentHistoryProjection.merge(native, listOf(input))
        assertEquals(
            listOf("before", "input", "answer"),
            projected.map { it.native?.value?.optString("id") ?: it.fact!!.key },
        )
        val archived = listOf(native[0], message("run", "input", 200), native[1])
        assertEquals(
            listOf("before", "input", "answer"),
            IntentHistoryProjection.merge(archived, emptyList()).map {
                it.native!!.value.optString("id")
            },
        )
    }

    @Test
    fun workspaceErrorRequiresMatchingVisibleCause() {
        val run = command("run").put("result", JSONObject().put("workspace_error", "disk full"))
        val event =
            JSONObject()
                .put("command_id", "run")
                .put("level", "error")
                .put("message", "Fehler: disk full")
        assertEquals(true, IntentHistoryProjection.workspaceErrorShown(listOf(event), run))
        assertEquals(false, IntentHistoryProjection.workspaceErrorShown(emptyList(), run))
        assertEquals(
            false,
            IntentHistoryProjection.workspaceErrorShown(
                listOf(event.put("command_id", "other")),
                run,
            ),
        )
        event.put("command_id", "run").put("message", "Fehler")
        assertEquals(false, IntentHistoryProjection.workspaceErrorShown(listOf(event), run))
    }

    @Test
    fun deterministicResultUsesTerminalEventNotDispatchOrLaterValidation() {
        val run = command("run").put("created_unix_ms", 100)
        fun event(sequence: Int, at: Int, level: String) =
            JSONObject()
                .put("command_id", "run")
                .put("sequence", sequence)
                .put("created_unix_ms", at)
                .put("level", level)
        assertEquals(
            300L,
            IntentHistoryProjection.completionTime(
                listOf(event(1, 100, "info"), event(3, 500, "success"), event(2, 300, "success")),
                run,
            ),
        )
    }

    @Test
    fun nativeParentAnchorsInputEvenWhenAnswerClockPrecedesAcceptance() {
        val request = "00000000-0000-0000-0000-000000000001"
        val answer = message("run", "answer", 100)
        answer.value.put("parentID", IntentHistoryProjection.inputMessageId(request))
        val input =
            IntentHistoryProjection.Fact(
                200,
                2,
                1,
                "input",
                entry = JSONObject().put("request_id", request),
                source = "run",
            )
        val rows =
            IntentHistoryProjection.merge(
                listOf(message("run", "before", 50), answer),
                listOf(input),
            )
        assertEquals(
            listOf("before", "input", "answer"),
            rows.map { it.native?.value?.optString("id") ?: it.fact!!.key },
        )
    }

    private fun command(id: String, previous: String? = null, state: String = "succeeded") =
        JSONObject()
            .put("id", id)
            .put("state", state)
            .put("kind", "run_agent")
            .put(
                "agent_spec",
                JSONObject().put("role", "implementer").apply {
                    if (previous != null)
                        put(
                            "continuation",
                            JSONObject()
                                .put("root_command_id", previous)
                                .put("previous_command_id", previous),
                        )
                },
            )

    @Test
    fun laterArchivesCannotMoveEarlierNativeMessagesIntoTheReworkRound() {
        val original = "00000000-0000-0000-0000-000000000001"
        val rework = "00000000-0000-0000-0000-000000000002"
        val commands = mapOf(original to command(original), rework to command(rework, original))
        val ids =
            listOf(
                "msg_factory_" + original.replace("-", ""),
                "answer-first",
                "msg_factory_" + rework.replace("-", ""),
                "answer-second",
            )
        val rows =
            ids.mapIndexed { n, id ->
                ConversationHistory.Message(
                    rework,
                    JSONObject()
                        .put("id", id)
                        .put("text", "Complete text $n")
                        .put("time", JSONObject().put("created", 100 - n)),
                    n.toLong(),
                    n.toLong(),
                )
            }
        val owned = IntentHistoryProjection.ownedMessages(commands, rows)
        assertEquals(listOf(original, original, rework, rework), owned.map { it.source })
        assertEquals(ids, owned.map { it.value.getString("id") })
        assertEquals(rows.map { it.value.toString() }, owned.map { it.value.toString() })
    }

    @Test
    fun oldContextPagesCannotResurrectCompletedAttempts() {
        val finished = command("run", state = "succeeded")
        val stale = command("run", state = "accepted")
        val merged = IntentHistoryProjection.mergeCommands(mapOf("run" to finished), listOf(stale))
        assertEquals("succeeded", merged.getValue("run").getString("state"))
    }

    @Test
    fun footerAndCurrentStepUseTheLatestContinuationNotTheOriginalAssignedCommand() {
        val original = command("original").put("created_unix_ms", 100)
        val continued = command("continued", "original", "accepted").put("created_unix_ms", 200)
        val unrelated = command("unrelated").put("created_unix_ms", 300)
        assertSame(
            continued,
            IntentHistoryProjection.currentCommand(
                mapOf("original" to original, "continued" to continued, "unrelated" to unrelated),
                original,
            ),
        )
    }

    @Test
    fun contextRefreshUpdatesRecoveryAndClearsResolvedProblems() {
        val intent = JSONObject().put("id", "intent").put("revision", 2)
        val problem =
            JSONObject().put("ticket_id", "intent").put("reason", "workspace fixture failed")
        val snapshot =
            JSONObject()
                .put("intent_problems", JSONArray().put(problem))
                .put("commands", JSONArray().put(command("run", state = "succeeded")))
        val context =
            JSONObject()
                .put("intent", JSONObject(intent.toString()).put("revision", 3))
                .put("commands", JSONArray().put(command("run", state = "accepted")))
        val resolved = IntentHistoryProjection.applyContext(snapshot, context, intent)
        assertEquals(0, resolved.getJSONArray("intent_problems").length())
        assertEquals(
            "succeeded",
            resolved.getJSONArray("commands").getJSONObject(0).getString("state"),
        )
        assertEquals(
            3L,
            resolved.getJSONObject("_intent_context").getJSONObject("intent").getLong("revision"),
        )
        assertFalse(
            "History context must not rebuild a snapshot ticket table",
            resolved.has("tickets"),
        )
        context
            .put("intent", JSONObject(intent.toString()).put("revision", 4))
            .put("problem", problem)
        val failed =
            IntentHistoryProjection.applyContext(
                resolved,
                context,
                resolved.getJSONObject("_intent_context").getJSONObject("intent"),
            )
        assertEquals(
            "workspace fixture failed",
            failed.getJSONArray("intent_problems").getJSONObject(0).getString("reason"),
        )
        assertEquals(
            "The original snapshot remains immutable",
            1,
            snapshot.getJSONArray("intent_problems").length(),
        )
    }

    @Test
    fun delayedContextCannotRestoreAProblemThatWasAlreadyResolved() {
        val current = JSONObject().put("id", "intent").put("revision", 10)
        val projects = JSONArray().put(JSONObject().put("id", "other"))
        val snapshot = JSONObject().put("intent_problems", JSONArray()).put("projects", projects)
        val context =
            JSONObject()
                .put("intent", JSONObject().put("id", "intent").put("revision", 9))
                .put(
                    "problem",
                    JSONObject().put("ticket_id", "intent").put("reason", "obsolete failure"),
                )
        val merged = IntentHistoryProjection.applyContext(snapshot, context, current)
        assertSame(
            "Unrelated snapshot tables must not be reserialized",
            projects,
            merged.getJSONArray("projects"),
        )
        assertEquals(10L, current.getLong("revision"))
        assertFalse(merged.has("tickets"))
        assertEquals(0, merged.getJSONArray("intent_problems").length())
    }

    @Test
    fun compactPhaseRefreshKeepsTheFullHistoricalExecutionOutput() {
        val full =
            command("run").put("result", JSONObject().put("git_summary", "Complete Git output"))
        val header = command("run")
        val merged = IntentHistoryProjection.mergeCommands(mapOf("run" to full), listOf(header))
        assertEquals(
            "Complete Git output",
            merged.getValue("run").getJSONObject("result").getString("git_summary"),
        )
        assertFalse("Do not change the original metadata page", header.has("result"))
    }

    @Test
    fun savedNativeFormsStayAnswerableAcrossIntentPhasesAndKeepTheirIdentity() {
        fun question(id: String, command: String, state: String = "pending") =
            JSONObject()
                .put("id", id)
                .put("command_id", command)
                .put("state", state)
                .put("revision", 7)
                .put(
                    "external",
                    JSONObject()
                        .put("kind", "form")
                        .put("external_id", "form-$id")
                        .put(
                            "payload",
                            JSONObject(
                                """{"title":"Questions","metadata":{"kind":"question"},"fields":[
                    {"key":"q0","title":"Choose","type":"string","required":true,
                    "options":[{"value":"safe","label":"Safe approach"}]}
                ]}"""
                            ),
                        ),
                )
        val saved = question("native-question", "review-run")
        val queued = question("queued-question", "implementer-run", "answer_queued")
        val closed = question("closed-question", "review-run", "answered")
        val unrelated = question("other-intent", "other-run")
        val selected =
            IntentHistoryProjection.replyQuestions(
                setOf("review-run", "implementer-run"),
                listOf(saved, queued, closed, unrelated),
            )
        assertEquals(
            listOf("native-question", "queued-question"),
            selected.map { it.getString("id") },
        )
        val reply =
            OpenCodeQuestion.Reply(requireNotNull(OpenCodeQuestion.from(selected.first())), null)
        assertFalse(reply.ready())
        reply.choices.single().select("safe")
        assertTrue(reply.ready())
        assertEquals("""{"q0":"safe"}""", reply.answer().toString())
        assertEquals("native-question", reply.question.id())
        val restored =
            OpenCodeQuestion.Reply(requireNotNull(OpenCodeQuestion.from(saved)), reply.draft())
        assertEquals(reply.answer().toString(), restored.answer().toString())
    }
}
