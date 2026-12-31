package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.os.SystemClock
import android.util.Base64
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Toolbar
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AppTranscriptInteractionTest : AppFlowFixture() {
    @Test
    fun intentComposerUsesOpenCodeLayoutAndOneConfigurableSubmitAction() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                sample.getJSONArray("server_capabilities").put("intent-runner-selection-v1")
                sample.getJSONArray("server_capabilities").put("intent-grill-me-v1")
                sample.put(
                    "runners",
                    JSONArray()
                        .put(JSONObject().put("id", "runner-choice").put("name", "Test-Runner")),
                )
                sample
                    .getJSONArray("commands")
                    .getJSONObject(0)
                    .put("agent_spec", JSONObject().put("role", "implementer"))
                factory.reply(SNAPSHOT, 200, sample.toString())
                click("Anmelden")
                click("Navigation öffnen")
                selectProject("Projekt auswählen", "Testprojekt")
                click("+ Intent")
                compose.waitForIntentInput()
                val title = waitLabel("neuer Intent")
                compose.waitForText("Modus")
                compose.waitForText("Einreihen")
                compose.assertActionEnabled("Erweiterte Optionen", true)
                compose.assertActionEnabled("Bilder und Dateien hinzufügen", true)
                instrument.runOnMainSync({
                    assertNotNull(find(activity.getWindow().getDecorView(), "Zurück", false))
                    assertNull(
                        find(activity.getWindow().getDecorView(), "Navigation öffnen", false)
                    )
                    val header = title.getParent() as ViewGroup
                    for (i in 0..<header.getChildCount()) assertFalse(
                        header.getChildAt(i) is Toolbar
                    )
                    assertNull(find(activity.getWindow().getDecorView(), "Grill me", false))
                    assertNull(spinner(activity.getWindow().getDecorView()))
                })
                click("Erweiterte Optionen")
                dialogNode("Modell")
                dialogNode("MCPs")
                clickMenuItem("Grill me")
                click("Erweiterte Optionen")
                clickMenuItem("Runner: Auto Runner")
                clickMenuItem("Test-Runner")
                click("Zurück")
                click("Navigation öffnen")
                click("+ Intent")
                click("Erweiterte Optionen")
                dialogNode("Grill me")
                clickMenuItem("Runner: Test-Runner")
                clickMenuItem("Test-Runner")

                val route = "POST /v1/tasks/submit"
                for (choice in
                    arrayOf<String>("Entwurf & neu", "Einreihen & neu", "Entwurf", "Einreihen")) {
                    val current = compose.intentInputId()
                    fill("Was soll bearbeitet werden?", choice + " testen")
                    selectIntentMode(choice)
                    compose.waitForText("Modus")
                    compose.waitForText(choice)
                    val admitted =
                        JSONObject()
                            .put("id", "admitted")
                            .put("project_id", "demo")
                            .put("status", if (choice.startsWith("Entwurf")) "draft" else "backlog")
                            .toString()
                    factory.hold(route, 200, admitted).use { gate ->
                        click(choice)
                        gate.await()
                        val submitted = JSONObject(requireNotNull(gate.body))
                        assertEquals(choice.startsWith("Entwurf"), submitted.getBoolean("draft"))
                        assertFalse(submitted.has("next_intent"))
                        assertEquals(
                            choice + " testen",
                            submitted.getJSONObject("task").getString("prompt"),
                        )
                        if (choice == "Entwurf & neu") {
                            assertEquals(
                                "runner-choice",
                                submitted.getJSONObject("runner_selection").getString("runner_id"),
                            )
                            assertTrue(submitted.getBoolean("grill_me"))
                        } else {
                            assertFalse(submitted.has("runner_selection"))
                            assertFalse(submitted.has("grill_me"))
                        }
                        assertEquals(current.toLong(), compose.intentInputId().toLong())
                    }
                    if (choice.endsWith("& neu")) {
                        compose.waitForIntentDetach(current)
                        assertEquals("", compose.intentText())
                        compose.waitForText(choice)
                    } else {
                        waitLabel("Intents")
                        if (choice == "Entwurf") {
                            click("Navigation öffnen")
                            click("+ Intent")
                        }
                    }
                }
                assertEquals(4, factory.count(route).toLong())
            }
        )
    }

    @Test
    fun archiveImagePreviewOpensOverTheExistingTranscript() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val bitmap = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)
                val bytes = ByteArrayOutputStream()
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, bytes)
                bitmap.recycle()
                val attachment =
                    JSONObject()
                        .put("name", "Testbild")
                        .put("mime", "image/png")
                        .put("data", Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP))
                val entry = conversationEntry("image", 1, 1, "Nachricht mit Bild")
                entry.getJSONObject("message").put("content", JSONArray().put(attachment))
                factory.reply(
                    "GET /v1/commands/run/archive/window?conversation=true",
                    200,
                    JSONObject()
                        .put("latest_sequence", 1)
                        .put("next_after", 1)
                        .put("entries", JSONArray().put(entry))
                        .put("status", JSONObject().put("final_scan_complete", true))
                        .toString(),
                )
                openDemoSessions(factory, vault)
                click("Testsession")
                val original = waitLabel("Nachricht mit Bild")
                val thumbnail = compose.controlSize("Bild vergrößern: Testbild")
                assertEquals(FactoryStyle.dp(activity, 80).toLong(), thumbnail[0].toLong())
                assertEquals(thumbnail[0].toLong(), thumbnail[1].toLong())
                click("Bild vergrößern: Testbild")
                compose.waitForControl("Bildvorschau schließen")
                val preview = compose.controlSize("Bildvorschau: Testbild")
                assertTrue(
                    preview[1] > activity.getResources().getDisplayMetrics().heightPixels / 2
                )
                compose.assertControlAbsent("Bild entfernen: Testbild")
                instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
                assertSame(original, waitLabel("Nachricht mit Bild"))
            }
        )
    }

    @Test
    fun composerImageDeletesOnlyFromTheLargePreviewAndPersists() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val bitmap = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)
                val bytes = ByteArrayOutputStream()
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, bytes)
                bitmap.recycle()
                val image =
                    JSONObject()
                        .put("name", "Entwurfsbild")
                        .put("mime", "image/png")
                        .put("data", Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP))
                val key = "draft:" + factory.endpoint() + ":demo"
                vault.put(
                    key,
                    JSONObject().put("prompt", "Bildentwurf").put("images", JSONArray().put(image)),
                )
                click("Anmelden")
                click("Navigation öffnen")
                selectProject("Projekt auswählen", "Testprojekt")
                click("+ Intent")
                val size = compose.controlSize("Bild vergrößern: Entwurfsbild")
                assertEquals(FactoryStyle.dp(activity, 80).toLong(), size[0].toLong())
                assertEquals(size[0].toLong(), size[1].toLong())
                compose.assertControlAbsent("Bild entfernen: Entwurfsbild")
                click("Bild vergrößern: Entwurfsbild")
                click("Bildvorschau schließen")
                compose.waitForControl("Bild vergrößern: Entwurfsbild")
                click("Bild vergrößern: Entwurfsbild")
                click("Bild entfernen: Entwurfsbild")
                compose.assertControlAbsent("Bild vergrößern: Entwurfsbild")
                assertEquals(
                    0,
                    requireNotNull(vault.get(key)).getJSONArray("images").length().toLong(),
                )
                assertEquals("Bildentwurf", requireNotNull(vault.get(key)).getString("prompt"))
            }
        )
    }

    @Test
    fun composerModelAndMcpChoicesAreRestoredAndSubmitted() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                factory.reply("GET /v1/model-settings/setup", 200, "{\"managed\":true}")
                factory.reply(
                    "GET /v1/model-settings",
                    200,
                    "{\"accesses\":[{\"id\":\"provider\",\"name\":\"Test-Provider\",\"models\":[\"test-model\"]}]}",
                )
                factory.reply(
                    "GET /v1/model-settings/accesses/provider/status",
                    200,
                    "{\"state\":\"ready\"}",
                )
                factory.reply(
                    "GET /v1/projects/demo/mcp/local",
                    200,
                    "{\"required\":[],\"optional\":[\"test-mcp\"]}",
                )
                factory.reply(
                    "GET /v1/mcp/local/choices",
                    200,
                    "[{\"id\":\"test-mcp\",\"name\":\"Test-MCP\"}]",
                )
                click("Anmelden")
                click("Navigation öffnen")
                selectProject("Projekt auswählen", "Testprojekt")
                click("+ Intent")
                fill("Was soll bearbeitet werden?", "Modellauswahl testen")
                click("Erweiterte Optionen")
                clickMenuItem("Modell")
                clickMenuItem("test-model / Test-Provider")
                click("Erweiterte Optionen")
                clickMenuItem("MCPs")
                clickMenuItem("Test-MCP")
                clickMenuItem("Speichern")
                click("Zurück")
                click("Navigation öffnen")
                click("+ Intent")
                val draft = requireNotNull(vault.get("draft:" + factory.endpoint() + ":demo"))
                assertEquals("test-model", draft.getJSONObject("implementer").getString("model_id"))
                assertEquals(0, draft.getJSONArray("local_mcps").length().toLong())
                selectIntentMode("Einreihen")
                factory
                    .hold(
                        "POST /v1/tasks/submit-with-model",
                        200,
                        "{\"id\":\"admitted\",\"project_id\":\"demo\",\"status\":\"backlog\"}",
                    )
                    .use { gate ->
                        click("Einreihen")
                        gate.await()
                        val body = JSONObject(requireNotNull(gate.body))
                        assertFalse(body.has("request_id"))
                        assertFalse(body.getJSONObject("submission").has("request_id"))
                        assertEquals(
                            "Modellauswahl testen",
                            body
                                .getJSONObject("submission")
                                .getJSONObject("task")
                                .getString("prompt"),
                        )
                        assertEquals(
                            "provider",
                            body.getJSONObject("implementer").getString("access_id"),
                        )
                        assertEquals(
                            "test-model",
                            body.getJSONObject("implementer").getString("model_id"),
                        )
                        assertEquals(0, body.getJSONArray("local_mcps").length().toLong())
                    }
                waitLabel("Intents")
            }
        )
    }

    @Test
    fun openCodeFromIntentFollowsNewEntriesOnlyAtTheEnd() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val sample = JSONObject(snapshot(false))
                sample.put("manual_sessions", JSONArray().put("run"))
                sample.getJSONArray("commands").getJSONObject(0).put("state", "accepted")
                sample
                    .getJSONArray("tickets")
                    .getJSONObject(0)
                    .put("status", "manual_held")
                    .put("execution_command", "run")
                factory.reply(SNAPSHOT, 200, sample.toString())
                factory.reply("GET /v1/tasks/intent/history", 200, "{\"entries\":[]}")
                val window = "GET /v1/commands/run/archive/window?conversation=true"
                val jump = "Zum aktuellsten Eintrag"
                val entries = JSONArray()
                for (i in 1..60) entries.put(
                    conversationEntry("row-" + i, i.toLong(), i.toLong(), "Antwort " + i)
                )
                factory.reply(
                    window,
                    200,
                    JSONObject().put("latest_sequence", 60).put("entries", entries).toString(),
                )
                factory.reply(window + "&after=60", 200, "{\"next_after\":60,\"entries\":[]}")

                vault.put("project-choice:" + factory.endpoint(), JSONObject().put("id", "demo"))
                click("Anmelden")
                click("Navigation öffnen")
                click("Intents")
                click("Testintent")
                click("Weitere Intent-Aktionen")
                val item = Rect()
                dialogNode("OpenCode anzeigen").getBoundsInScreen(item)
                tap(intArrayOf(item.centerX(), item.centerY()))
                val newest = waitLabel("Antwort 60")
                val scroll = requireNotNull(ancestor<ScrollView>(newest, ScrollView::class.java))
                compose.waitForInput()
                assertNewestEntryVisible(requireNotNull(scroll), newest)
                assertFalse(controlExists(jump))

                replyConversationEntry(factory, window, 61)
                assertNewestEntryVisible(requireNotNull(scroll), waitLabel("Antwort 61"))
                assertFalse(controlExists(jump))

                instrument.runOnMainSync({ scroll.scrollTo(0, 0) })
                compose.waitForText(jump)
                val overlay = (scroll.getParent() as ViewGroup).getChildAt(3)
                instrument.waitForIdleSync()
                instrument.runOnMainSync({
                    val viewport = scroll.getParent() as View
                    assertSame(viewport, overlay.getParent())
                    assertTrue(
                        kotlin.math.abs(
                            viewport.getWidth() - overlay.getLeft() - overlay.getRight()
                        ) <= 1
                    )
                    assertTrue(overlay.getBottom() < scroll.getBottom())
                })
                // A live excerpt must not pull the reader away from older entries.
                factory.reply(
                    "GET /v1/commands/run/excerpt",
                    200,
                    """
                    {"messages":[{"id":"row-62","kind":"assistant","text":"Live-Antwort 62"}]}
                    
                    """
                        .trimIndent(),
                )
                val last = waitLabel("Live-Antwort 62")
                instrument.waitForIdleSync()
                instrument.runOnMainSync({
                    assertEquals(0, scroll.getScrollY().toLong())
                    assertTrue(overlay.isShown())
                    assertFalse(last.getGlobalVisibleRect(Rect()))
                })
                tap(center(overlay))
                assertNewestEntryVisible(requireNotNull(scroll), last)
                assertFalse(controlExists(jump))
                replyConversationEntry(factory, window, 62)
                assertNewestEntryVisible(requireNotNull(scroll), waitLabel("Antwort 62"))
                instrument.runOnMainSync({
                    assertFalse(hasLabel(requireNotNull(scroll), "Live-Antwort 62"))
                })
                replyConversationEntry(factory, window, 63)
                assertNewestEntryVisible(requireNotNull(scroll), waitLabel("Antwort 63"))
            }
        )
    }

    @Test
    fun openCodePagesHistoryWithoutMovingTheVisibleEntry() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                openDemoSessions(factory, vault)
                val window = "GET /v1/commands/run/archive/window?conversation=true"
                val recent =
                    JSONArray().put(conversationEntry("first", 40, 9, "Erste sichtbare Antwort"))
                for (i in 10..39) recent.put(
                    conversationEntry("entry-" + i, i.toLong(), i.toLong(), "Antwort " + i)
                )
                recent.put(conversationEntry("last", 41, 41, "Neueste Antwort"))
                factory.reply(
                    window,
                    200,
                    JSONObject()
                        .put("latest_sequence", 41)
                        .put("next_before", 9)
                        .put("entries", recent)
                        .toString(),
                )
                factory.reply(window + "&after=41", 200, "{\"next_after\":41,\"entries\":[]}")
                click("Testsession")
                val newest = waitLabel("Neueste Antwort")
                val scroll = requireNotNull(ancestor<ScrollView>(newest, ScrollView::class.java))
                instrument.waitForIdleSync()
                instrument.runOnMainSync({
                    assertTrue(scroll.getScrollY() > 0)
                    assertFalse(scroll.canScrollVertically(1))
                    assertFalse(hasLabel(activity.getWindow().getDecorView(), "Älteste Antwort"))
                    scroll.scrollTo(0, 0)
                })
                assertEquals(0, factory.count(window + "&before=9").toLong())
                val link = waitLabel("Ältere Einträge laden...")
                val first = waitLabel("Erste sichtbare Antwort")
                val anchor = intArrayOf(0)
                instrument.runOnMainSync({
                    val linkOrigin = IntArray(2)
                    val firstOrigin = IntArray(2)
                    link.getLocationOnScreen(linkOrigin)
                    first.getLocationOnScreen(firstOrigin)
                    assertEquals(
                        (firstOrigin[0] + first.getPaddingLeft()).toLong(),
                        (linkOrigin[0] + link.getPaddingLeft()).toLong(),
                    )
                    anchor[0] = labelPosition(scroll, "Erste sichtbare Antwort")
                })
                factory.hold(window + "&before=9", 503, "{}").use { gate ->
                    tap(center(link))
                    gate.await()
                    compose.assertActionReason(
                        "Ältere Einträge laden...",
                        "Ältere Einträge werden gerade geladen.",
                    )
                    instrument.runOnMainSync({
                        assertTrue(link is ConversationActionView)
                        assertEquals(
                            anchor[0].toLong(),
                            labelPosition(scroll, "Erste sichtbare Antwort").toLong(),
                        )
                    })
                    gate.assertSingleRequest()
                }
                waitLabel("Ältere Einträge laden...")
                factory
                    .hold(
                        window + "&before=9",
                        200,
                        JSONObject()
                            .put("latest_sequence", 42)
                            .put(
                                "entries",
                                JSONArray()
                                    .put(conversationEntry("early", 42, 1, "Älteste Antwort"))
                                    .put(
                                        conversationEntry(
                                            "other",
                                            2,
                                            2,
                                            "Ein weiterer älterer Eintrag",
                                        )
                                    )
                                    .put(
                                        conversationEntry(
                                            "other-2",
                                            3,
                                            3,
                                            "Noch ein älterer Eintrag",
                                        )
                                    ),
                            )
                            .toString(),
                    )
                    .use { gate ->
                        tap(center(link))
                        gate.await()
                        gate.assertSingleRequest()
                    }
                waitLabel("Älteste Antwort")
                instrument.waitForIdleSync()
                instrument.runOnMainSync({
                    assertEquals(
                        anchor[0].toLong(),
                        labelPosition(scroll, "Erste sichtbare Antwort").toLong(),
                    )
                    assertTrue(labelPosition(scroll, "Älteste Antwort") < anchor[0])
                    assertEquals(View.GONE.toLong(), link.getVisibility().toLong())
                })
                assertEquals(1, factory.count(window).toLong())
                assertEquals(2, factory.count(window + "&before=9").toLong())
                assertEquals(0, factory.count(ARCHIVE + "0").toLong())
                factory.reply(
                    window + "&after=41",
                    200,
                    JSONObject()
                        .put("next_after", 43)
                        .put(
                            "entries",
                            JSONArray()
                                .put(conversationEntry("early", 43, 1, "Frühe Antwort korrigiert")),
                        )
                        .toString(),
                )
                factory.reply(window + "&after=43", 200, "{\"next_after\":43,\"entries\":[]}")
                waitLabel(
                    "Frühe Antwort korrigiert"
                ) // Older page must not move the live cursor to 42.
                assertEquals(0, factory.count(window + "&after=42").toLong())
            }
        )
    }

    @Test
    fun openCodeKeepsDraftDuringLiveUpdatesAndDiscussionActionsInMenu() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val active = JSONObject(snapshot(false))
                active.put(
                    "server_capabilities",
                    JSONArray(
                        mutableListOf<String>(
                            IntentState.CAPABILITY,
                            "session-chat-v1",
                            "intent-discussion-v1",
                            "session-prompt-queue-v1",
                        )
                    ),
                )
                active.put("manual_sessions", JSONArray().put("run"))
                active.put(
                    "runners",
                    JSONArray()
                        .put(
                            JSONObject(
                                "{\"id\":\"runner\",\"name\":\"Test runner\",\"connection\":\"online\",\"capabilities\":[\"session-prompt-queue-v1\"]}"
                            )
                        ),
                )
                val run = active.getJSONArray("commands").getJSONObject(0)
                run.put("state", "accepted")
                    .put("runner_id", "runner")
                    .put("agent_progress", JSONObject().put("phase", "running"))
                    .put(
                        "agent_spec",
                        JSONObject()
                            .put("discussion", true)
                            .put("profile", JSONObject().put("model_id", "Test model")),
                    )
                active
                    .getJSONArray("tickets")
                    .getJSONObject(0)
                    .put("execution_command", "run")
                    .put("routing_note", "Diskussion offen")
                    .put("status", "discussion_running")
                factory.reply(SNAPSHOT, 200, active.toString())
                val window = "GET /v1/commands/run/archive/window?conversation=true"
                factory.reply(
                    window,
                    200,
                    JSONObject()
                        .put("latest_sequence", 1)
                        .put(
                            "entries",
                            JSONArray().put(conversationEntry("answer", 1, 1, "Erste Antwort")),
                        )
                        .toString(),
                )
                openDemoSessions(factory, vault)
                click("Testsession")
                val dots = waitLabel("OpenCode arbeitet")
                waitLabel("Erste Antwort")
                val draft = compose.inputId()
                compose.waitForAction("Prompt senden")
                val scroll =
                    requireNotNull(
                        ancestor<ScrollView>(waitLabel("Erste Antwort"), ScrollView::class.java)
                    )
                val viewport = scroll.getParent() as View
                val heights = IntArray(2)
                assertEquals("", compose.inputText())
                fill("OpenCode-Prompt", "Zeile 1")
                instrument.waitForIdleSync()
                compose.waitForText("Test model · Test runner")
                instrument.runOnMainSync({
                    val footer = dots.getParent() as LinearLayout
                    val composer = footer.getParent() as ViewGroup
                    val surface = composer.getParent() as ViewGroup
                    assertEquals(viewport.getBottom().toLong(), composer.getTop().toLong())
                    assertTrue(dots is ConversationActivityView)
                    assertTrue(
                        "Activity must fit inside the action row",
                        dots.getHeight() <= footer.getHeight(),
                    )
                    val frame = surface.getParent() as View
                    assertEquals(
                        (frame.getWidth() - frame.getPaddingLeft() - frame.getPaddingRight())
                            .toLong(),
                        scroll.getWidth().toLong(),
                    )
                    val page = scroll.getChildAt(0) as ViewGroup
                    val transcript = page.getChildAt(1)
                    assertEquals(0, transcript.getLeft().toLong())
                    assertEquals(scroll.getWidth().toLong(), transcript.getRight().toLong())
                    assertEquals(
                        Color.BLACK.toLong(),
                        (page.getBackground() as ColorDrawable).getColor().toLong(),
                    )
                    assertEquals(
                        Color.BLACK.toLong(),
                        (composer.getBackground() as ColorDrawable).getColor().toLong(),
                    )
                })
                heights[0] = compose.inputHeight()
                fill("OpenCode-Prompt", "1\n2\n3\n4\n5")
                instrument.waitForIdleSync()
                heights[1] = compose.inputHeight()
                assertTrue(heights[1] > heights[0])
                fill("OpenCode-Prompt", "1\n2\n3\n4\n5\n6")
                instrument.waitForIdleSync()
                assertEquals(heights[1].toLong(), compose.inputHeight().toLong())
                fill("OpenCode-Prompt", "Mein Entwurf")
                compose.assertActionEnabled("Prompt senden", true)
                factory.hold("POST /v1/commands/run/queued-prompt", 409, "{}").use { gate ->
                    click("Prompt senden")
                    gate.await()
                    assertEquals(
                        "Mein Entwurf",
                        JSONObject(requireNotNull(gate.body)).getString("prompt"),
                    )
                    waitLabel("Mein Entwurf")
                }
                assertFalse(controlExists("Ohne Umsetzung abschließen"))
                assertFalse(controlExists("Umsetzung einreihen"))
                click("OpenCode-Aktionen")
                assertFalse(controlExists("Umsetzung einreihen"))
                assertFalse(controlExists("Ohne Umsetzung abschließen"))
                instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
                assertEquals(draft.toLong(), compose.inputId().toLong())

                val entries =
                    JSONArray().put(conversationEntry("answer", 2, 1, "Überarbeitete Antwort"))
                val rows = 100
                for (i in 0..<rows) entries.put(
                    conversationEntry("row-" + i, (3 + i).toLong(), (2 + i).toLong(), "Zeile " + i)
                )
                entries.put(
                    conversationEntry(
                        "tail",
                        (rows + 3).toLong(),
                        (rows + 2).toLong(),
                        "Aktuellster Eintrag",
                    )
                )
                val history =
                    JSONObject()
                        .put("latest_sequence", rows + 3)
                        .put("next_after", rows + 3)
                        .put("entries", entries)
                        .toString()
                factory.reply(window + "&after=1", 200, history)
                val latestDelta = window + "&after=" + (rows + 3)
                val noChanges =
                    JSONObject().put("next_after", rows + 3).put("entries", JSONArray()).toString()
                factory.reply(latestDelta, 200, noChanges)
                run.put("state", "succeeded")
                active
                    .getJSONArray("tickets")
                    .getJSONObject(0)
                    .put("status", "discussion_needs_decision")
                factory.reply(SNAPSHOT, 200, active.toString())
                waitLabel("Aktuellster Eintrag")
                waitLabel("Überarbeitete Antwort")
                val badge = waitLabel(IntentState.DiscussionNeedsDecision.label(true))
                assertEquals(draft.toLong(), compose.inputId().toLong())
                click("OpenCode-Aktionen")
                windowControl("Anhang auswählen", false, true)
                instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
                assertEquals("Mein Entwurf", compose.inputText())
                assertEquals(
                    Color.WHITE.toLong(),
                    compose.textColor(IntentState.DiscussionNeedsDecision.label(true)).toLong(),
                )
                instrument.runOnMainSync({
                    assertFalse(hasLabel(activity.getWindow().getDecorView(), "Diskussion"))
                    assertFalse(hasLabel(activity.getWindow().getDecorView(), "OpenCode arbeitet"))
                })
                click("OpenCode-Aktionen")
                assertTrue(windowControl("Umsetzung einreihen", false).isEnabled())
                val refresh = windowControl("Aktualisieren", false)
                instrument.runOnMainSync({
                    scroll.scrollTo(0, 0)
                    assertTrue(scroll.canScrollVertically(1))
                })
                factory.hold(latestDelta, 200, noChanges).use { gate ->
                    compose.clickAction("Aktualisieren")
                    gate.await()
                }
                val deadline = SystemClock.uptimeMillis() + 5000
                val atEnd = booleanArrayOf(false)
                do {
                    instrument.runOnMainSync({ atEnd[0] = !scroll.canScrollVertically(1) })
                    if (!atEnd[0]) Thread.sleep(40)
                } while (!atEnd[0] && SystemClock.uptimeMillis() < deadline)
                assertTrue("Manually refreshing must scroll to the newest entry", atEnd[0])
                val ticket = active.getJSONArray("tickets").getJSONObject(0)
                val receipt =
                    JSONObject(ticket.toString())
                        .put("revision", 10)
                        .put("status", "implementation_queued")
                        .put("execution_command", JSONObject.NULL)
                        .put("routing_note", "Umsetzung nach Diskussion")
                factory
                    .hold(
                        "POST /v1/tasks/" + ticket.getString("id") + "/discussion",
                        200,
                        receipt.toString(),
                    )
                    .use { handoff ->
                        click("OpenCode-Aktionen")
                        val enqueue = windowControl("Umsetzung einreihen", false, true)
                        assertTrue(enqueue.isEnabled())
                        instrument.runOnMainSync({ enqueue.performClick() })
                        handoff.await()
                        waitLabel(
                            IntentState.DiscussionNeedsDecision.label(true)
                        ) // Pending HTTP response: stay in discussion.
                    }
                waitLabel("Umsetzung eingereiht. Warte auf die Implementer-Session …")
                active.getJSONArray("tickets").put(0, receipt.put("execution_command", "work"))
                active
                    .getJSONArray("commands")
                    .put(
                        JSONObject(run.toString()).put("id", "work").put("agent_spec", JSONObject())
                    )
                factory.reply(
                    "GET /v1/commands/work/archive/window?conversation=true",
                    200,
                    JSONObject()
                        .put("latest_sequence", 1)
                        .put("next_after", 1)
                        .put(
                            "entries",
                            JSONArray()
                                .put(conversationEntry("work", 1, 1, "Implementer ist gestartet")),
                        )
                        .toString(),
                )
                factory.reply(SNAPSHOT, 200, active.toString())
                waitLabel("Implementer ist gestartet")
            }
        )
    }
}
