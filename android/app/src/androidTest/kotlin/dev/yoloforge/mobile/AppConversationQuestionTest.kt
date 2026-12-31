package dev.yoloforge.mobile

import android.graphics.Color
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AppConversationQuestionTest : AppFlowFixture() {
    @Test
    fun openCodeQuestionChoiceAppearsInReadOnlyPromptAndRequiresSubmit() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                sample.getJSONArray("server_capabilities").put("question-answer-images-v1")
                val question = questionToolFixture()
                val image =
                    JSONObject()
                        .put("name", "answer.png")
                        .put("mime", "image/png")
                        .put("data", "iVBORw0KGgo=")
                vault.put(
                    "opencode-reply:" + factory.endpoint() + ":tool-question",
                    JSONObject()
                        .put("version", 1)
                        .put("fields", JSONObject())
                        .put("images", JSONArray().put(image)),
                )
                val run = sample.getJSONArray("commands").getJSONObject(0)
                run.put("state", "accepted")
                    .put("agent_progress", JSONObject().put("phase", "waiting_input"))
                sample.put("questions", JSONArray().put(question))
                factory.reply(SNAPSHOT, 200, sample.toString())
                val window = "GET /v1/commands/run/archive/window?conversation=true"
                factory.reply(
                    window,
                    200,
                    JSONObject()
                        .put("latest_sequence", 1)
                        .put(
                            "entries",
                            JSONArray()
                                .put(conversationEntry("tool", 1, 1, "Ich brauche eine Auswahl.")),
                        )
                        .toString(),
                )
                factory.reply(window + "&after=1", 200, "{\"next_after\":1,\"entries\":[]}")
                click("Anmelden")
                click("Navigation öffnen")
                click("Chats")
                click("Testsession")
                compose.waitForInput()
                compose.assertInputEnabled(false)
                compose.assertActionEnabled("Antwort abgeben", false)
                compose.assertActionEnabled("Bilder hinzufügen", true)
                instrument.runOnMainSync({
                    assertFalse(hasLabel(activity.getWindow().getDecorView(), "OpenCode arbeitet"))
                })
                compose.clickText("Zeitnah umsetzen")
                compose.assertInputEnabled(false)
                compose.assertActionEnabled("Antwort abgeben", true)
                assertEquals("Zeitnah umsetzen", compose.inputText())
                assertEquals(0, factory.count("POST /v1/questions/tool-question/answer").toLong())
                factory.hold("POST /v1/questions/tool-question/answer", 200, "{}").use { answer ->
                    click("Antwort abgeben")
                    answer.await()
                    val request = JSONObject(requireNotNull(answer.body))
                    assertEquals("yes", request.getJSONObject("answer").getString("q0"))
                    assertEquals(
                        "answer.png",
                        request.getJSONArray("images").getJSONObject(0).getString("name"),
                    )
                    waitLabel("\nZeitnah umsetzen\n")
                    waitLabel("OpenCode arbeitet")
                    question
                        .put("state", "answered")
                        .put("revision", 2)
                        .put("answer", JSONObject().put("q0", "yes"))
                    factory.reply(SNAPSHOT, 200, sample.toString())
                    factory.reply(
                        "GET /v1/commands/run/excerpt",
                        200,
                        """
                        {"messages":[{"id":"tool","kind":"assistant","text":"Ich brauche eine Auswahl."},
                        {"id":"result","kind":"assistant","text":"Ich setze es um."}]}
                        
                        """
                            .trimIndent(),
                    )
                }
                waitLabel("Ich setze es um.")
                val answered = waitLabel("Beantwortet")
                compose.waitForText("Beantwortet")
                val badge = compose.textBounds("Beantwortet")
                val questionBounds = compose.textBounds("Wie soll es weitergehen?")
                val answerBounds = compose.textBounds("\nZeitnah umsetzen\n")
                val resultBounds = compose.textBounds("Ich setze es um.")
                assertEquals(Color.WHITE.toLong(), compose.textColor("Beantwortet").toLong())
                instrument.runOnMainSync({
                    val position = IntArray(2)
                    answered.getLocationInWindow(position)
                    assertEquals((position[0] + answered.getWidth()).toLong(), badge[2].toLong())
                    assertTrue(badge[0] < badge[2])
                })
                assertTrue(badge[1] < questionBounds[1])
                assertTrue(questionBounds[1] < answerBounds[1])
                assertTrue(answerBounds[1] < resultBounds[1])
                run.put("state", "succeeded")
                factory.reply(SNAPSHOT, 200, sample.toString())
                waitLabel("Fertig")
                factory.reply(
                    window + "&after=1",
                    200,
                    JSONObject()
                        .put("next_after", 2)
                        .put("status", JSONObject().put("final_scan_complete", true))
                        .put(
                            "entries",
                            JSONArray()
                                .put(conversationEntry("result", 2, 2, "Archivierte Fortsetzung")),
                        )
                        .toString(),
                )
                waitLabel("Archivierte Fortsetzung")
                instrument.runOnMainSync({
                    val decor = activity.getWindow().getDecorView()
                    assertFalse(hasLabel(decor, "OpenCode arbeitet"))
                    assertFalse(hasLabel(decor, "Ich setze es um."))
                    assertTrue(hasLabel(decor, "Wie soll es weitergehen?"))
                })
                assertEquals(1, factory.count(window).toLong())
                assertEquals(0, factory.count("POST /v1/commands/run/manual-prompt").toLong())
            }
        )
    }

    @Test
    fun openCodeShowsArchivedToolQuestionWithoutAFactoryForm() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val entry = conversationEntry("archived-question", 1, 1, "")
                entry
                    .getJSONObject("message")
                    .put(
                        "content",
                        JSONArray(
                            """
                            [{"type":"tool","name":"question","state":{"status":"completed",
                              "input":{"questions":[{"question":"Welche Variante soll verwendet werden?"}]}}}]
                            
                            """
                                .trimIndent()
                        ),
                    )
                factory.reply(
                    "GET /v1/commands/run/archive/window?conversation=true",
                    200,
                    JSONObject()
                        .put("next_after", 1)
                        .put("entries", JSONArray().put(entry))
                        .toString(),
                )
                openDemoSessions(factory, vault)
                click("Testsession")
                waitLabel("Welche Variante soll verwendet werden?")
                assertFalse(controlExists("Rückfrage öffnen"))
            }
        )
    }

    @Test
    fun openCodeShowsWorkingDotsBeforeThePromptReceipt() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                sample.put("manual_sessions", JSONArray().put("run"))
                factory.reply(SNAPSHOT, 200, sample.toString())
                openDemoSessions(factory, vault)
                click("Testsession")
                fill("OpenCode-Prompt", "Ein weiterer Prompt")
                instrument.runOnMainSync({
                    assertFalse(hasLabel(activity.getWindow().getDecorView(), "OpenCode arbeitet"))
                })
                factory.hold("POST /v1/commands/run/manual-prompt", 409, "{}").use { gate ->
                    click("Prompt senden")
                    gate.await()
                    waitLabel("OpenCode arbeitet")
                }
            }
        )
    }

    // Clipboard routing now runs against the real Compose field in ComposerClipboardComposeTest.
    @Test
    fun openCodeQuestionReusesThePromptForFreeTextAndRestoresTheChatDraft() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                val question = questionToolFixture()
                sample.put("manual_sessions", JSONArray().put("run"))
                factory.reply(SNAPSHOT, 200, sample.toString())
                openDemoSessions(factory, vault)
                click("Testsession")
                val normalPrompt = compose.inputId()
                fill("OpenCode-Prompt", "Mein bisheriger Entwurf")
                sample.put("questions", JSONArray().put(question))
                factory.reply(SNAPSHOT, 200, sample.toString())
                compose.clickText("Eigene Antwort")
                assertEquals(normalPrompt.toLong(), compose.inputId().toLong())
                fill("OpenCode-Prompt", "Bitte später umsetzen.")
                compose.clickText("Zeitnah umsetzen")
                compose.assertInputEnabled(false)
                compose.clickText("Eigene Antwort")
                assertEquals("Bitte später umsetzen.", compose.inputText())
                factory.hold("POST /v1/questions/tool-question/answer", 200, "{}").use { answer ->
                    click("Antwort abgeben")
                    answer.await()
                    assertEquals(
                        "Bitte später umsetzen.",
                        JSONObject(requireNotNull(answer.body))
                            .getJSONObject("answer")
                            .getString("q0"),
                    )
                    waitLabel("\nBitte später umsetzen.\n")
                    question
                        .put("state", "answered")
                        .put("revision", 2)
                        .put("answer", JSONObject().put("q0", "Bitte später umsetzen."))
                    factory.reply(SNAPSHOT, 200, sample.toString())
                }
                compose.waitForAction("Prompt senden")
                assertEquals(normalPrompt.toLong(), compose.inputId().toLong())
                assertEquals("Mein bisheriger Entwurf", compose.inputText())
            }
        )
    }

    @Test
    fun openCodeQuestionCollectsMultipleFieldsBeforeSending() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                val question = questionToolFixture()
                val fields =
                    question
                        .getJSONObject("external")
                        .getJSONObject("payload")
                        .getJSONArray("fields")
                fields.getJSONObject(0).put("type", "multiselect").put("required", true)
                fields.put(
                    JSONObject(
                        """
                        {"key":"q1","title":"Umgebung","type":"string","required":true,"description":"In welcher Umgebung?",
                          "options":[{"value":"staging","label":"In Staging"}]}
                        
                        """
                            .trimIndent()
                    )
                )
                fields.put(
                    JSONObject(
                        """
                        {"key":"q2","title":"Kommentar","type":"string","required":true}
                        
                        """
                            .trimIndent()
                    )
                )
                sample.put("questions", JSONArray().put(question))
                factory.reply(SNAPSHOT, 200, sample.toString())
                click("Anmelden")
                click("Navigation öffnen")
                click("Chats")
                click("Testsession")
                click("Prüfen & absenden")
                compose.assertActionEnabled("Antworten absenden", false)
                compose.clickText("Offen · q0")
                compose.clickText("Zeitnah umsetzen")
                compose.clickText("Nicht umsetzen")
                compose.clickText("Offen · Umgebung")
                compose.clickText("In Staging")
                compose.clickText("Offen · Kommentar")
                fill("OpenCode-Prompt", "Dritte Antwort")
                click("Prüfen & absenden")
                compose.waitForText("Kommentar: Dritte Antwort")
                val path = "POST /v1/questions/tool-question/answer"
                assertEquals(0, factory.count(path).toLong())
                factory.hold(path, 200, "{}").use { answer ->
                    click("Antworten absenden")
                    answer.await()
                    val body = JSONObject(requireNotNull(answer.body)).getJSONObject("answer")
                    assertEquals("[\"yes\",\"no\"]", body.getJSONArray("q0").toString())
                    assertEquals("staging", body.getString("q1"))
                    assertEquals("Dritte Antwort", body.getString("q2"))
                }
            }
        )
    }

    @Test
    fun oldDiscussionQuestionsDoNotBlockPromptsOrHandoff() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val state = JSONObject(snapshot(false))
                state.put("manual_sessions", JSONArray().put("run"))
                state.put(
                    "server_capabilities",
                    JSONArray().put(IntentState.CAPABILITY).put("intent-discussion-v1"),
                )
                val root = state.getJSONArray("commands").getJSONObject(0)
                root
                    .put("created_unix_ms", 1)
                    .put("agent_spec", JSONObject().put("discussion", true))
                val turn = JSONObject(root.toString()).put("id", "turn").put("created_unix_ms", 2)
                turn
                    .getJSONObject("agent_spec")
                    .put("continuation", JSONObject().put("root_command_id", "run"))
                state.getJSONArray("commands").put(turn)
                val ticket = state.getJSONArray("tickets").getJSONObject(0)
                ticket
                    .put("execution_command", "turn")
                    .put("status", "discussion_needs_decision")
                    .put("routing_note", "Diskussion offen")
                state.put(
                    "questions",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("id", "old-question")
                                .put("command_id", "run")
                                .put("state", "unknown")
                        )
                        .put(
                            JSONObject()
                                .put("id", "last-question")
                                .put("command_id", "turn")
                                .put("state", "unknown")
                        ),
                )
                factory.reply(SNAPSHOT, 200, state.toString())
                val turnArchive = "GET /v1/commands/turn/archive/window?conversation=true"
                val nextArchive = "GET /v1/commands/next/archive/window?conversation=true"
                val complete = JSONObject().put("final_scan_complete", true)
                val unchanged =
                    JSONObject()
                        .put("next_after", 1)
                        .put("status", complete)
                        .put("entries", JSONArray())
                        .toString()
                factory.reply(turnArchive + "&after=1", 200, unchanged)
                factory.reply(nextArchive + "&after=1", 200, unchanged)
                factory.reply(
                    turnArchive,
                    200,
                    JSONObject()
                        .put("latest_sequence", 1)
                        .put("status", complete)
                        .put(
                            "entries",
                            JSONArray().put(conversationEntry("first", 1, 1, "Diskussion beendet")),
                        )
                        .toString(),
                )
                openDemoSessions(factory, vault)
                click("Testsession")
                waitLabel("Diskussion beendet")
                waitLabel(IntentState.DiscussionNeedsDecision.label(true))

                val next = JSONObject(turn.toString()).put("id", "next").put("created_unix_ms", 3)
                fill("OpenCode-Prompt", "Bitte noch ein Detail klären.")
                compose.assertActionEnabled("Prompt senden", true)
                factory
                    .hold(
                        "POST /v1/commands/run/manual-prompt",
                        200,
                        JSONObject().put("command", next).toString(),
                    )
                    .use { prompt ->
                        click("Prompt senden")
                        prompt.await()
                        assertEquals(
                            "Bitte noch ein Detail klären.",
                            JSONObject(requireNotNull(prompt.body)).getString("prompt"),
                        )
                    }
                state.getJSONArray("commands").put(next)
                ticket.put("execution_command", "next")
                factory.reply(
                    nextArchive,
                    200,
                    JSONObject()
                        .put("latest_sequence", 1)
                        .put("status", complete)
                        .put(
                            "entries",
                            JSONArray()
                                .put(conversationEntry("next-answer", 1, 2, "Detail geklärt")),
                        )
                        .toString(),
                )
                factory.reply(SNAPSHOT, 200, state.toString())
                val answer = waitLabel("Detail geklärt")
                val enqueue = windowControl("Umsetzung einreihen", false)
                assertTrue(enqueue.isEnabled())
                val scroll =
                    requireNotNull(
                        ancestor<ConversationViewport.TranscriptScroll>(
                            answer,
                            ConversationViewport.TranscriptScroll::class.java,
                        )
                    )
                instrument.runOnMainSync({ scroll.jumpToEnd() })
                val receipt =
                    JSONObject(ticket.toString())
                        .put("revision", 10)
                        .put("status", "implementation_queued")
                        .put("execution_command", JSONObject.NULL)
                        .put("routing_note", "Umsetzung nach Diskussion")
                factory.hold("POST /v1/tasks/intent/discussion", 200, receipt.toString()).use {
                    handoff ->
                    tap(center(enqueue))
                    handoff.await()
                    assertEquals(
                        "implement",
                        JSONObject(requireNotNull(handoff.body)).getString("action"),
                    )
                    state.getJSONArray("tickets").put(0, receipt)
                    factory.reply(SNAPSHOT, 200, state.toString())
                }
                waitLabel("Umsetzung eingereiht. Warte auf die Implementer-Session …")
            }
        )
    }
}
