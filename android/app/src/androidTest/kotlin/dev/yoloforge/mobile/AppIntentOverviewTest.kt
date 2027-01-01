package dev.yoloforge.mobile

import android.view.KeyEvent
import android.view.View
import android.widget.ScrollView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.viewpager.widget.ViewPager
import java.util.Collections
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AppIntentOverviewTest : AppFlowFixture() {
    @Test
    fun overviewShowsRoutingAndWaitsForAcceptance() {
        val flow = IntentFlow(null)
        val ticket = JSONObject().put("status", "backlog")
        assertEquals(IntentFlow.ROUTING.toLong(), flow.stage(ticket).toLong())
        ticket.put("draft", true).put("status", "draft")
        assertEquals(-1, flow.stage(ticket).toLong())
        ticket
            .put("draft", false)
            .put("status", "waiting_acceptance")
            .put("state_changed_unix_ms", 1)
        assertEquals(IntentFlow.RESULT.toLong(), flow.stage(ticket).toLong())
        ticket.put("status", "accepted")
        assertEquals(-1, flow.stage(ticket).toLong())
        ticket.put("status", "cancelled")
        assertEquals(-1, flow.stage(ticket).toLong())
    }

    @Test
    fun intentCardsCombineReferenceAndStatusInOnePill() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                val tickets = sample.getJSONArray("tickets")
                tickets.getJSONObject(0).put("key", "DEMO-1")
                tickets.put(
                    JSONObject(
                        "{\"id\":\"draft\",\"project_id\":\"demo\",\"status\":\"draft\",\"draft\":true,\"prompt\":\"Unnummerierter Entwurf\",\"intent_title\":\"Automatischer Draft-Titel\"}"
                    )
                )
                tickets.put(
                    JSONObject(
                        "{\"id\":\"archive\",\"key\":\"DEMO-2\",\"project_id\":\"demo\",\"status\":\"cancelled\",\"intent_title\":\"Testarchiv\"}"
                    )
                )
                factory.reply(SNAPSHOT, 200, sample.toString())
                selectDemo()
                click("Overview")
                assertIntentPill("Testintent", "DEMO-1: Eingereiht", FactoryStyle.AMBER)
                click("Navigation öffnen")
                click("Intents")
                assertIntentPill("Testintent", "DEMO-1: Eingereiht", FactoryStyle.AMBER)
                click("Entwurf (1)")
                assertIntentPill("Automatischer Draft-Titel", "Entwurf", FactoryStyle.MUTED)
                assertFalse(controlExists("Bearbeiten"))
                assertFalse(controlExists("Einreihen"))
                click("Archiv (1)")
                assertIntentPill("Testarchiv", "DEMO-2: Abgebrochen", FactoryStyle.MUTED)
            }
        )
    }

    @Test
    fun blockedIntentOffersRecoveryDirectly() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                sample
                    .getJSONArray("commands")
                    .put(
                        JSONObject(
                            "{\"id\":\"prep\",\"stream_id\":\"stream\",\"kind\":\"prepare_workspace\",\"state\":\"failed\"}"
                        )
                    )
                val ticket = sample.getJSONArray("tickets").getJSONObject(0)
                ticket.put("status", "blocked").put("execution_command", "prep").put("revision", 1)
                sample.put(
                    "intent_problems",
                    JSONArray()
                        .put(
                            JSONObject(
                                """
                                {"ticket_id":"intent","command_id":"prep","reason":"Worktree fehlgeschlagen","solution":"retry_workspace"}
                                
                                """
                                    .trimIndent()
                            )
                        ),
                )
                factory.reply(SNAPSHOT, 200, sample.toString())
                click("Anmelden")
                click("Navigation öffnen")
                assertFalse(controlExists("Inbox"))
                click("Intents")
                click("Testintent")
                waitLabel("Testintent")
                assertLabel("Worktree fehlgeschlagen")
                val action = windowControl("Lösung annehmen", false)
                factory.hold("POST /v1/tasks/intent/accept-solution", 200, "{}").use { recovery ->
                    click("Lösung annehmen")
                    dialogNode("Annehmen")
                    assertCompactConfirmationBounds()
                    click("Annehmen")
                    recovery.await()
                    val request = JSONObject(requireNotNull(recovery.body))
                    assertEquals("prep", request.getString("previous_command"))
                    assertEquals(1, request.getLong("expected_revision"))
                    ticket
                        .put("status", "backlog")
                        .put("execution_command", JSONObject.NULL)
                        .put("revision", 2)
                    factory.reply(SNAPSHOT, 200, sample.toString())
                }
                waitForDetach(action)
                assertFalse(controlExists("Lösung annehmen"))
                assertLabel("Testintent")
                click("Zurück")
                waitLabel("Intents")
            }
        )
    }

    @Test
    fun overviewSnapsThroughFourColumnsAndOpensSessionsDirectly() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                val projects = sample.getJSONArray("projects")
                projects.getJSONObject(0).put("max_sessions", 6)
                projects.put(
                    demo(false)
                        .put("id", "other")
                        .put("name", "Anderes Projekt")
                        .put("max_sessions", 2)
                )
                val tickets = sample.getJSONArray("tickets")
                for (i in 0..35) tickets.put(
                    JSONObject()
                        .put("id", "execute-" + i)
                        .put("project_id", "demo")
                        .put("status", "in_progress")
                        .put("created_unix_ms", i)
                        .put("execution_command", "run")
                        .put("prompt", "Implementierung " + i)
                        .put("intent_title", "Implementierung " + i)
                )
                tickets.put(
                    JSONObject()
                        .put("id", "other-intent")
                        .put("project_id", "other")
                        .put("status", "backlog")
                        .put("prompt", "Anderer Intent")
                )
                factory.reply(SNAPSHOT, 200, sample.toString())
                val conversation = "GET /v1/commands/run/archive/window?conversation=true"
                factory.reply(conversation, 200, "{\"entries\":[]}")
                factory.reply("GET /v1/tasks/intent/history", 200, "{\"entries\":[]}")
                click("Anmelden")
                click("Navigation öffnen")
                selectProject("Projekt auswählen", "Testprojekt")
                waitView("Factory-Menü", false)
                click("Overview")

                val routed = windowControl("Testintent", false)
                val pager = ancestor<ViewPager>(routed, ViewPager::class.java)
                val routingScroll =
                    requireNotNull(ancestor<ScrollView>(routed, ScrollView::class.java))
                assertSnapped(requireNotNull(pager), 0)
                assertFalse(controlExists("Nur aktuelles Projekt"))
                assertFalse(controlExists("Aktuellen Session-Text in den Kacheln anzeigen"))
                tap(center(windowControl("Overview-Optionen", false)))
                assertNotNull(
                    windowControl("Aktuellen Session-Text in den Kacheln anzeigen", false)
                )
                assertFalse(controlExists("Nur aktuelles Projekt"))
                instrument.runOnMainSync({
                    assertNull(find(requireNotNull(routingScroll), "Anderer Intent", false))
                })
                instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)

                swipe(requireNotNull(pager), .88f, .48f, .12f, .50f)
                assertSnapped(requireNotNull(pager), 1)
                waitLabel("Implementer (36 Intents) · Limit 6")
                val first = windowControl("Implementierung 0", false)
                val executionScroll =
                    requireNotNull(ancestor<ScrollView>(first, ScrollView::class.java))
                swipe(requireNotNull(executionScroll), .52f, .82f, .50f, .24f)
                assertSnapped(requireNotNull(pager), 1)
                instrument.runOnMainSync({ assertTrue(executionScroll.getScrollY() > 0) })
                swipe(requireNotNull(pager), .88f, .48f, .12f, .50f)
                assertSnapped(requireNotNull(pager), 2)
                swipe(requireNotNull(pager), .88f, .48f, .12f, .50f)
                assertSnapped(requireNotNull(pager), 3)
                swipe(requireNotNull(pager), .88f, .48f, .12f, .50f)
                assertSnapped(requireNotNull(pager), 3)
                swipe(requireNotNull(pager), .12f, .48f, .88f, .50f)
                assertSnapped(requireNotNull(pager), 2)
                swipe(requireNotNull(pager), .12f, .48f, .88f, .50f)
                assertSnapped(requireNotNull(pager), 1)
                instrument.runOnMainSync({
                    assertTrue(executionScroll.getScrollY() > 0)
                    assertEquals(0, routingScroll.getScrollY().toLong())
                    executionScroll.scrollTo(0, 0)
                })
                factory.hold(conversation, 200, "{\"entries\":[]}").use { gate ->
                    tap(center(first))
                    gate.await()
                    waitLabel("Implementierung 0")
                    assertEquals(0, factory.count("GET /v1/tasks/execute-0/history").toLong())
                }
                click("Zurück")
                val reopened =
                    ancestor<ViewPager>(
                        windowControl("Implementierung 0", false),
                        ViewPager::class.java,
                    )
                assertSnapped(requireNotNull(reopened), 1)
                swipe(requireNotNull(reopened), .12f, .48f, .88f, .50f)
                assertSnapped(requireNotNull(reopened), 0)
                val reads = factory.count(conversation)
                tap(center(windowControl("Testintent", false)))
                waitLabel("Testintent")
                assertLabel("Testprojekt")
                assertFalse(controlExists("Navigation öffnen"))
                assertLabel("Für diesen Intent gibt es noch keine OpenCode-Session.")
                assertEquals(reads.toLong(), factory.count(conversation).toLong())
                assertEquals(0, factory.count("GET /v1/tasks/intent/history").toLong())

                val back = windowControl("Zurück", false)
                click("OpenCode-Aktionen")
                assertNotNull(windowControl("Intent-Details", false))
                assertFalse(controlExists("Archiv und Anhänge"))
                val refresh = windowControl("Aktualisieren", false)
                val history =
                    JSONObject()
                        .put(
                            "entries",
                            JSONArray()
                                .put(
                                    conversationEntry(
                                        "overview",
                                        1,
                                        1,
                                        "Antwort aus der neuen Session",
                                    )
                                ),
                        )
                        .toString()
                factory.hold(conversation, 200, history).use { gate ->
                    tickets
                        .getJSONObject(0)
                        .put("status", "in_progress")
                        .put("execution_command", "run")
                    factory.reply(conversation, 200, history)
                    factory.reply(SNAPSHOT, 200, sample.toString())
                    compose.clickAction("Aktualisieren")
                    gate.await()
                }
                waitLabel("Testintent")
                waitLabel("Antwort aus der neuen Session")
                assertSame(back, windowControl("Zurück", false))
                assertFalse(controlExists("Für diesen Intent gibt es noch keine OpenCode-Session."))
                click("Zurück")
                waitLabel("Overview")

                click("Navigation öffnen")
                assertTrue(
                    center(windowControl("Overview", false))[1] <
                        center(windowControl("Intents", false))[1]
                )
                factory.hold(SNAPSHOT, 200, sample.toString()).use { switched ->
                    selectProject("Testprojekt", "Anderes Projekt")
                    switched.await()
                    waitLabel("Wird geladen …")
                    assertFalse(controlExists("Anderer Intent"))
                    val query = JSONObject(requireNotNull(switched.body))
                    assertEquals("overview", query.getString("view"))
                    assertEquals("other", query.getString("project"))
                    assertEquals("other", query.getString("overview_project"))
                }
                waitView("Factory-Menü", false)
                instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
                val other = waitLabel("Anderer Intent")
                assertFalse(controlExists("Testintent"))
                val otherPager = ancestor<ViewPager>(other, ViewPager::class.java)
                swipe(requireNotNull(otherPager), .88f, .48f, .12f, .50f)
                assertSnapped(requireNotNull(otherPager), 1)
                waitLabel("Implementer (0 Intents) · Limit 2")
            }
        )
    }

    @Test
    fun completedOverviewIntentShowsHistoryForEachRun() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                sample.getJSONArray("server_capabilities").put("intent-implementation-prompt-v1")
                sample
                    .getJSONArray("tickets")
                    .getJSONObject(0)
                    .put("status", "waiting_acceptance")
                    .put("execution_command", "tail")
                    .put("state_changed_unix_ms", System.currentTimeMillis())
                    .put("updated_unix_ms", System.currentTimeMillis())
                sample
                    .getJSONArray("streams")
                    .getJSONObject(0)
                    .put("ticket_ids", JSONArray().put("intent"))
                val commands = sample.getJSONArray("commands")
                val root =
                    commands
                        .getJSONObject(0)
                        .put("created_unix_ms", 1)
                        .put("agent_progress", JSONObject().put("phase", "succeeded"))
                        .put("agent_spec", JSONObject().put("role", "implementer"))
                commands.put(
                    JSONObject(root.toString())
                        .put("id", "tail")
                        .put("created_unix_ms", 2)
                        .put(
                            "agent_spec",
                            JSONObject()
                                .put("continuation", JSONObject().put("root_command_id", "run")),
                        )
                )
                commands.put(
                    JSONObject(root.toString())
                        .put("id", "review")
                        .put("created_unix_ms", 3)
                        .put(
                            "agent_spec",
                            JSONObject().put("role", "reviewer").put("review_of", "intent"),
                        )
                )
                commands.put(
                    JSONObject(root.toString())
                        .put("id", "merge")
                        .put("created_unix_ms", 4)
                        .put("agent_spec", JSONObject().put("role", "merger"))
                )
                commands.put(
                    JSONObject(root.toString())
                        .put("id", "git")
                        .put("created_unix_ms", 3)
                        .put(
                            "agent_spec",
                            JSONObject().put("role", "approved-publication").put("prompt", "review"),
                        )
                )
                val route =
                    JSONObject(root.toString())
                        .put("id", "route")
                        .put("created_unix_ms", 0)
                        .put("agent_spec", JSONObject().put("role", "orchestrator"))
                val ticket = sample.getJSONArray("tickets").getJSONObject(0)
                val context =
                    JSONObject()
                        .put("intent", ticket)
                        .put("commands", JSONArray(commands.toString()).put(route))
                        .put("streams", sample.getJSONArray("streams"))
                        .put(
                            "integration",
                            JSONObject(
                                """{"progress":{"status":"integrated"},"steps":[{"kind":"conflict","at_ms":2}]}"""
                            ),
                        )
                factory.reply("GET /v1/desktop/intents/intent/context", 200, context.toString())
                factory.reply(
                    "GET /v1/desktop/intents/intent/context?complete=true",
                    200,
                    JSONObject()
                        .put("context", context)
                        .put("payload", ticket)
                        .put("inputs", JSONObject().put("entries", JSONArray()))
                        .put("history", JSONObject().put("entries", JSONArray()))
                        .toString(),
                )
                // Overview and subsequent scoped snapshots contain only current turns, not
                // historical phases.
                commands.remove(4)
                commands.remove(3)
                commands.remove(2)
                factory.reply(SNAPSHOT, 200, sample.toString())
                val empty =
                    "{\"status\":{\"final_scan_complete\":true},\"next_after\":0,\"entries\":[]}"
                factory.reply("GET /v1/commands/tail/archive/window?conversation=true", 200, empty)
                factory.reply("GET /v1/commands/tail/excerpt", 200, "null")
                factory.reply(
                    "GET /v1/commands/review/archive/window?conversation=true",
                    200,
                    empty,
                )
                factory.reply(
                    "GET /v1/commands/run/archive/window?conversation=true",
                    200,
                    completedHistory("Implementierung abgeschlossen"),
                )
                factory.reply(
                    "GET /v1/commands/merge/archive/window?conversation=true",
                    200,
                    completedHistory("Merge abgeschlossen"),
                )
                factory.reply(
                    "GET /v1/commands/git/archive/window?conversation=true",
                    200,
                    JSONObject()
                        .put("next_after", 1)
                        .put("status", JSONObject().put("final_scan_complete", true))
                        .put(
                            "entries",
                            JSONArray().put(conversationEntry("git-result", 1, 3, "Git-Ausgabe")),
                        )
                        .toString(),
                )
                val mergeLog =
                    Collections.nCopies(21, "Git output").joinToString("\n") +
                        "\nEnd of recorded output"
                factory.reply(
                    "GET /v1/tasks/intent/agent-log/integrator",
                    200,
                    JSONObject()
                        .put(
                            "entries",
                            JSONArray()
                                .put(
                                    JSONObject()
                                        .put("sequence", 1)
                                        .put("message", "Git Merge eingereiht")
                                        .put("created_unix_ms", 1)
                                        .put("log", mergeLog)
                                ),
                        )
                        .toString(),
                )
                factory.reply(
                    "GET /v1/tasks/intent/agent-log/orchestrator",
                    200,
                    "{\"entries\":[{\"sequence\":2,\"message\":\"Plan erstellt\",\"created_unix_ms\":2,\"log\":\"Runner ausgewählt\"}," +
                        "{\"sequence\":1,\"message\":\"Orchestrator eingereiht\",\"created_unix_ms\":1}]}",
                )

                vault.put("project-choice:" + factory.endpoint(), JSONObject().put("id", "demo"))
                click("Anmelden")
                val pager =
                    requireNotNull(
                        ancestor<ViewPager>(waitLabel("Orchestrator (0)"), ViewPager::class.java)
                    )
                instrument.runOnMainSync({ pager.setCurrentItem(IntentFlow.RESULT, false) })
                val card = windowControl("Testintent", false)
                factory.hold(SNAPSHOT, 503, "{}").use { refresh ->
                    tap(center(card))
                    waitLabel("Implementierung abgeschlossen")
                }
                factory.reply(SNAPSHOT, 200, sample.toString())
                assertFalse(controlExists("Ältere Einträge laden..."))
                compose.waitForAction("Ansicht auswählen: Implementer")
                compose.assertPhaseGlyphsVisible()
                compose.assertActionEnabled("Bilder und Dateien hinzufügen", true)
                compose.waitForAction("Prompt senden")
                choosePhase("Implementer", "Orchestrator")
                val planHeading = waitLogLine(" · Plan erstellt")
                val queuedHeading = waitLogLine(" · Orchestrator eingereiht")
                instrument.runOnMainSync({
                    val decor = activity.getWindow().getDecorView()
                    assertEquals(
                        FactoryStyle.PURPLE.toLong(),
                        planHeading.getCurrentTextColor().toLong(),
                    )
                    assertEquals(
                        FactoryStyle.PURPLE.toLong(),
                        queuedHeading.getCurrentTextColor().toLong(),
                    )
                    assertFalse(hasLabel(decor, "Runner ausgewählt"))
                    val headingRow = planHeading.getParent() as View
                    assertTrue(headingRow.performClick())
                    assertTrue(hasLabel(decor, "Runner ausgewählt"))
                    assertFalse(hasLabel(decor, "Orchestrator eingereiht"))
                    assertTrue(headingRow.performClick())
                    assertFalse(hasLabel(decor, "Runner ausgewählt"))
                    assertTrue((queuedHeading.getParent() as View).performClick())
                    assertTrue(hasLabel(decor, "Orchestrator eingereiht"))
                })
                click("Zurück")
                waitLabel("Implementierung abgeschlossen")
                factory
                    .hold(
                        "GET /v1/commands/review/excerpt",
                        200,
                        "{\"messages\":[{\"id\":\"review-msg\",\"kind\":\"assistant\",\"text\":\"Review abgeschlossen\"}]}",
                    )
                    .use { excerpt ->
                        choosePhase("Implementer", "Review")
                        excerpt.await()
                        instrument.runOnMainSync({
                            assertFalse(
                                hasLabel(
                                    activity.getWindow().getDecorView(),
                                    "Starte mit prompten ...",
                                )
                            )
                        })
                    }
                waitLabel("Review abgeschlossen")
                assertFalse(controlExists("Bilder und Dateien hinzufügen"))
                instrument.runOnMainSync({
                    assertFalse(
                        hasLabel(
                            activity.getWindow().getDecorView(),
                            "Implementierung abgeschlossen",
                        )
                    )
                })
                choosePhase("Review", "Integrator")
                waitLabel("Merge abgeschlossen")
                waitLabel("Git-Ausgabe")
                val mergeHeading = waitLogLine("Git Merge eingereiht")
                assertFalse(controlExists("… Vollständiges Log anzeigen"))
                instrument.runOnMainSync({ (mergeHeading.getParent() as View).performClick() })
                click("… Vollständiges Log anzeigen")
                val closeLog = windowControl("Log schließen", false)
                instrument.runOnMainSync({
                    assertNotNull(findLabel(closeLog.getRootView(), mergeLog))
                })
                instrument.runOnMainSync({ closeLog.performClick() })
                assertNotNull(windowControl("Ansicht auswählen: Integrator", false))
                assertFalse(controlExists("Git Merge"))
                assertFalse(controlExists("Integrator · Versuche"))
                instrument.runOnMainSync({
                    assertFalse(
                        hasLabel(activity.getWindow().getDecorView(), "Review abgeschlossen")
                    )
                })
            }
        )
    }

    @Test
    fun draftCardOpensPrefilledEditorWithDirectConfirmedDeletion() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val draftNote = "Entwurf — noch nicht freigegeben"
                val fixture = JSONObject(snapshot(false))
                fixture.put(
                    "server_capabilities",
                    JSONArray().put(IntentState.CAPABILITY).put("delete-intent-v2"),
                )
                val ticket = fixture.getJSONArray("tickets").getJSONObject(0)
                ticket
                    .put("draft", true)
                    .put("status", "draft")
                    .put("key", "DEMO-1")
                    .put("revision", 7)
                    .put("routing_note", draftNote)
                factory.reply(SNAPSHOT, 200, fixture.toString())
                vault.put("project-choice:" + factory.endpoint(), JSONObject().put("id", "demo"))
                click("Anmelden")
                waitLabel("Overview")
                click("Navigation öffnen")
                click("Intents")
                click("Entwurf (1)")
                compose.waitForAction("Testintent")
                assertFalse(controlExists("Entwurf verwalten"))
                factory.hold("POST /v1/tasks/intent/edit", 500, "{}").use { request ->
                    compose.clickAction("Testintent")
                    request.await()
                    val body = JSONObject(requireNotNull(request.body))
                    assertEquals(ticket.getLong("revision"), body.getLong("expected_revision"))
                    assertFalse(body.optBoolean("keep_queued"))
                    request.replyWith(
                        200,
                        JSONObject()
                            .put("ticket", ticket)
                            .put("edit_token", body.getString("request_id"))
                            .toString(),
                    )
                    request.assertSingleRequest()
                }
                assertEquals("Testintent", compose.intentText())
                val editor = compose.intentInputId()
                instrument.runOnMainSync({
                    assertFalse(hasLabel(activity.getWindow().getDecorView(), "Verlauf"))
                    assertFalse(
                        hasLabel(activity.getWindow().getDecorView(), "Weitere Intent-Aktionen")
                    )
                })
                fill("Was soll bearbeitet werden?", "Nicht gespeicherte Änderung")
                assertEquals(0, factory.count("POST /v1/tasks/submit").toLong())
                click("Intent löschen")
                compose.waitForText("Löschen")
                val bounds = compose.confirmationBounds()
                val display = activity.resources.displayMetrics
                assertTrue(
                    "Confirmation must remain compact: $bounds",
                    bounds.height < display.heightPixels / 2,
                )
                assertTrue(
                    "Confirmation must have side margins: $bounds",
                    bounds.width < display.widthPixels,
                )
                compose.clickText("Abbrechen")
                assertEquals("Nicht gespeicherte Änderung", compose.intentText())
                assertEquals(0, factory.count("DELETE /v1/tasks/intent/intent").toLong())
                val deleted =
                    JSONObject(ticket.toString()).put("draft", false).put("status", "cancelled")
                factory.hold("DELETE /v1/tasks/intent/intent", 200, deleted.toString()).use {
                    request ->
                    click("Intent löschen")
                    compose.clickText("Löschen")
                    request.await()
                    request.assertSingleRequest()
                    factory.reply(SNAPSHOT, 200, fixture.put("tickets", JSONArray()).toString())
                }
                compose.waitForIntentDetach(editor)
                assertNull(vault.get(IntentDraftState.editKey(factory.endpoint(), "intent")))
            }
        )
    }
}
