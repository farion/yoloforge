package dev.yoloforge.mobile

import android.os.SystemClock
import android.view.View
import android.view.ViewTreeObserver
import androidx.core.view.descendants
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** Exercises the actual card action, HTTP reader, UI delivery and first layout. */
class IntentOpeningNetworkTest : AppFlowFixture() {
    private fun showIntentList(factory: DelayedFactory, vault: Vault) {
        vault.put("project-choice:" + factory.endpoint(), JSONObject().put("id", "demo"))
        click("Anmelden")
        waitLabel("Overview")
        click("Navigation öffnen")
        click("Intents")
        instrument.runOnMainSync {
            val host = activity as MainActivity
            assertEquals("demo", host.projectId)
            assertEquals(Section.INTENTS, host.section)
            assertEquals(0, host.intentBucket)
            assertEquals("", host.intentQuery)
        }
        compose.waitForAction("Testintent")
    }

    private fun completedIntentSnapshot(): JSONObject {
        val sample = JSONObject(snapshot(false))
        sample.getJSONArray("server_capabilities").put("intent-history-input-v1")
        sample
            .getJSONArray("tickets")
            .getJSONObject(0)
            .put("status", "target_main_confirmed")
            .put("execution_command", "run")
            .put("revision", 31)
            .put("key", "YOLO-739")
        sample
            .getJSONArray("commands")
            .getJSONObject(0)
            .put("created_unix_ms", 1)
            .put("agent_spec", JSONObject().put("role", "merger").put("prompt", "Factory prompt"))
        return sample
    }

    @Test
    fun intentCardLoadsTheCompleteDocumentAndSessionNavigation() {
        withDelayedFactory(
            FactoryFlow { factory, vault ->
                val sample = completedIntentSnapshot()
                val intent = sample.getJSONArray("tickets").getJSONObject(0)
                val command = sample.getJSONArray("commands").getJSONObject(0)
                val reviewer =
                    JSONObject(command.toString())
                        .put("id", "review")
                        .put("created_unix_ms", 0)
                        .put("agent_spec", JSONObject().put("role", "reviewer"))
                val feedback =
                    conversationEntry(
                        "review-result",
                        1,
                        1,
                        """<background-result kind="subagent" sessionID="ses_one" state="completed" description="Review">Prüfung abgeschlossen</background-result>""",
                    )
                feedback.getJSONObject("message").put("type", "user")
                val reviewArchive =
                    JSONObject(completedHistory("")).put("entries", JSONArray().put(feedback))
                val questions = JSONArray()
                repeat(65) { index ->
                    questions.put(
                        JSONObject()
                            .put("id", "q$index")
                            .put("command_id", "run")
                            .put("state", "answered")
                            .put("revision", 1)
                            .put(
                                "external",
                                JSONObject()
                                    .put("kind", "future-form")
                                    .put("payload", JSONObject().put("message", "Frage $index")),
                            )
                    )
                }
                val context =
                    JSONObject()
                        .put("intent", intent)
                        .put("commands", JSONArray().put(reviewer).put(command))
                        .put("streams", sample.getJSONArray("streams"))
                        .put("questions", questions)
                        .put("next_before", JSONObject.NULL)
                val archive =
                    JSONObject(completedHistory("Vollständiger Verlauf geladen"))
                        .put("next_before", JSONObject.NULL)
                        .put("more_newer", false)
                val document =
                    JSONObject()
                        .put("context", context)
                        .put(
                            "payload",
                            JSONObject(intent.toString())
                                .put("description", "## Auftrag\nKompatibilität entfernen"),
                        )
                        .put(
                            "archives",
                            JSONObject().put("run", archive).put("review", reviewArchive),
                        )
                        .put("settings", JSONObject())
                        .put("inputs", JSONObject().put("entries", JSONArray()))
                        .put(
                            "history",
                            JSONObject(
                                """{"entries":[{"sequence":1,"created_unix_ms":1,"message":"Merge bestätigt"}]}"""
                            ),
                        )
                factory.reply(SNAPSHOT, 200, sample.toString())
                val route = "GET /v1/desktop/intents/intent/context?complete=true"
                factory.reply("GET /v1/desktop/intents/intent/context", 200, context.toString())
                val navigation =
                    factory.hold(
                        "GET /v1/commands/run/subagents",
                        200,
                        JSONObject()
                            .put("main_session_id", "ses_factory_run")
                            .put("entries", JSONArray())
                            .put("shells", JSONArray())
                            .toString(),
                    )
                factory.reply(
                    "GET /v1/commands/run/archive/window?conversation=true",
                    200,
                    archive.toString(),
                )
                factory.reply("GET /v1/tasks/intent/inputs", 200, "{\"entries\":[]}")
                factory.reply("GET /v1/tasks/intent/history", 200, "{\"entries\":[]}")
                showIntentList(factory, vault)
                val frame = CompletableFuture<Long>()
                val observer =
                    ViewTreeObserver.OnDrawListener {
                        val live = (activity as MainActivity).liveConversation
                        if (live?.historyReady == true && live.scroll.isShown && !frame.isDone) {
                            live.scroll.viewTreeObserver.registerFrameCommitCallback {
                                frame.complete(SystemClock.uptimeMillis())
                            }
                        }
                    }
                instrument.runOnMainSync {
                    activity.window.decorView.viewTreeObserver.addOnDrawListener(observer)
                }
                navigation.use {
                    val start = SystemClock.uptimeMillis()
                    factory.hold(route, 200, document.toString()).use { history ->
                        compose.clickAction("Testintent")
                        history.await()
                        instrument.runOnMainSync {
                            val live = requireNotNull((activity as MainActivity).liveConversation)
                            assertFalse(live.historyReady)
                            assertEquals(View.INVISIBLE, live.scroll.visibility)
                        }
                    }
                    navigation.await()
                    val elapsed = frame.get(8, TimeUnit.SECONDS) - start
                    instrument.runOnMainSync {
                        activity.window.decorView.viewTreeObserver.removeOnDrawListener(observer)
                    }
                    android.util.Log.i("IntentOpeningTest", "Card to committed frame: $elapsed ms")
                    waitLabel("Vollständiger Verlauf geladen")
                    compose.awaitComposeIdle()
                    assertTrue(compose.hasText("Merge bestätigt"))
                    assertHistoryReadKeepsActivityOpen()
                    instrument.runOnMainSync {
                        val live = requireNotNull((activity as MainActivity).liveConversation)
                        assertEquals(
                            (0..64).map { "q$it" },
                            live.displayedQuestions!!.map { it.getString("id") },
                        )
                        assertEquals(View.VISIBLE, live.scroll.visibility)
                        val rendered =
                            live.messages.descendants
                                .filterIsInstance<TranscriptPanelView>()
                                .flatMap { it.textBlocks() }
                                .joinToString("\n")
                        repeat(65) { index -> assertTrue(rendered.contains("Frage $index\"")) }
                        assertTrue(rendered.contains("Prüfung abgeschlossen"))
                        live.scroll.scrollTo(0, 0)
                        live.chooseIntentSection()
                    }
                    val bounds = android.graphics.Rect()
                    dialogNode(
                            activity.getString(R.string.intent_history_section_title, "Reviewer", 1)
                        )
                        .getBoundsInScreen(bounds)
                    tap(intArrayOf(bounds.centerX(), bounds.centerY()))
                    assertTrue("Card to committed frame: $elapsed ms", elapsed <= 1000)
                }
                assertHistoryReadKeepsActivityOpen(expectedRoot = "run")
                instrument.runOnMainSync {
                    assertTrue(Thread.getDefaultUncaughtExceptionHandler() is AppCrashHandler)
                    val live = requireNotNull((activity as MainActivity).liveConversation)
                    assertTrue(live.historyReady)
                    assertEquals(View.VISIBLE, live.scroll.visibility)
                    assertEquals("run", live.navigation.root)
                    assertEquals("", live.intentReadError)
                }
                assertEquals(1, factory.count(route))
                assertEquals(0, factory.count("GET /v1/desktop/intents/intent/context"))
                assertEquals(0, factory.count("POST /v1/questions/details"))
                assertEquals(0, factory.count("GET /v1/commands/run/execution-context"))
                assertEquals(0, factory.count("GET /v1/commands/review/execution-context"))
                assertEquals(
                    0,
                    factory.count("GET /v1/commands/review/archive/window?conversation=true"),
                )
                assertEquals(
                    0,
                    factory.count("GET /v1/commands/run/archive/window?conversation=true"),
                )
                assertEquals(0, factory.count("GET /v1/tasks/intent/inputs"))
                assertEquals(0, factory.count("GET /v1/tasks/intent/history"))
            }
        )
    }

    @Test
    fun failedIntentHistoryReadKeepsTheActivityOpenAndAllowsRetry() {
        withDelayedFactory(
            FactoryFlow { factory, vault ->
                factory.reply(SNAPSHOT, 200, completedIntentSnapshot().toString())
                val route = "GET /v1/desktop/intents/intent/context?complete=true"
                factory.reply(route, 503, "{}")
                instrument.runOnMainSync {
                    (activity as MainActivity).restoration.endpoint = "https://previous.example"
                }
                showIntentList(factory, vault)
                compose.clickAction("Testintent")
                waitLabel("Erneut versuchen")
                assertHistoryReadKeepsActivityOpen()
                instrument.runOnMainSync {
                    val live = requireNotNull((activity as MainActivity).liveConversation)
                    assertFalse(live.historyReady)
                    assertTrue(live.intentReadError.contains("503"))
                }
                val attempts = factory.count(route)
                factory.hold(route, 503, "{}").use { retry ->
                    tap(center(windowControl("Erneut versuchen", false, true)))
                    retry.await()
                    retry.assertSingleRequest()
                }
                assertHistoryReadKeepsActivityOpen()
                assertEquals(attempts + 1, factory.count(route))
            }
        )
    }

    private fun assertHistoryReadKeepsActivityOpen(expectedRoot: String? = null) {
        val deadline = SystemClock.uptimeMillis() + 5000
        do {
            var completed = false
            instrument.runOnMainSync {
                assertFalse("History completion must not finish MainActivity", activity.isFinishing)
                assertFalse(activity.isDestroyed)
                val live = requireNotNull((activity as MainActivity).liveConversation)
                completed =
                    !live.inFlight && (expectedRoot == null || live.navigation.root == expectedRoot)
            }
            if (completed) return
            SystemClock.sleep(20)
        } while (SystemClock.uptimeMillis() < deadline)
        fail("The history reader did not release its in-flight request")
    }
}
