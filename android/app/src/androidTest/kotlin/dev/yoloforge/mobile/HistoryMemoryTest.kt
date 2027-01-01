package dev.yoloforge.mobile

import android.os.Debug
import android.util.Log
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class HistoryMemoryTest {
    private fun rssKiB(): Long =
        File("/proc/self/status").useLines { lines ->
            lines
                .first { it.startsWith("VmRSS:") }
                .substringAfter(':')
                .substringBefore("kB")
                .trim()
                .toLong()
        }

    @Test
    fun repeatedChatAndIntentSwitchesWithStreamingUpdates() {
        val instrument = InstrumentationRegistry.getInstrumentation()
        val runtime = Runtime.getRuntime()
        val samples = mutableListOf<Long>()
        val vault = Vault(instrument.targetContext)
        val credentials = vault.get("credentials")
        try {
            vault.put("credentials", null)
            ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                scenario.onActivity { activity ->
                    activity.vault.put(
                        "credentials",
                        JSONObject().put("base", "https://factory.example").put("token", "test"),
                    )
                    activity.online = false
                    activity.foreground = false
                }
                repeat(8) { cycle ->
                    val chat = cycle % 2 == 0
                    val id = "history-$cycle"
                    val command =
                        JSONObject()
                            .put("id", "run")
                            .put("kind", "run_agent")
                            .put("state", "succeeded")
                            .put("agent_spec", JSONObject().put("role", "implementer"))
                    val intent =
                        JSONObject()
                            .put("id", id)
                            .put("project_id", "p")
                            .put("status", "target_main_confirmed")
                            .put("execution_command", "run")
                            .put("intent_title", "History $cycle")
                    val direct =
                        JSONObject()
                            .put("id", id)
                            .put("project_id", "p")
                            .put("state", "open")
                            .put("root_command_id", "run")
                    val snapshot =
                        JSONObject()
                            .put(
                                "server_capabilities",
                                JSONArray()
                                    .put(IntentState.CAPABILITY)
                                    .put("intent-history-input-v1"),
                            )
                            .put("commands", JSONArray().put(command))
                            .put(
                                "projects",
                                JSONArray().put(JSONObject().put("id", "p").put("name", "Test")),
                            )
                            .put("tickets", JSONArray().put(intent))
                            .put("directs", JSONArray().put(direct))
                    val entries = JSONArray()
                    repeat(1500) { i ->
                        val entry = conversationEntry("$id-$i", i + 1L, i + 1L, "Nachricht $i")
                        val message = entry.getJSONObject("message")
                        when (i % 5) {
                            0 -> message.put("type", "user")
                            1 ->
                                message
                                    .put("type", "shell")
                                    .put("command", "build $i")
                                    .put("output", "$i: completed\n".repeat(512))
                            2 ->
                                message.put(
                                    "image",
                                    JSONObject()
                                        .put("mime", "image/png")
                                        .put(
                                            "uri",
                                            "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
                                        ),
                                )
                            3 ->
                                message.put(
                                    "attachment",
                                    JSONObject()
                                        .put("mime", "application/pdf")
                                        .put("data", "YWJj".repeat(4096)),
                                )
                        }
                        entries.put(entry)
                    }
                    val archive =
                        JSONObject()
                            .put("entries", entries)
                            .put("next_after", 1500)
                            .put("latest_sequence", 1500)
                    scenario.onActivity { activity ->
                        activity.installViewFixture(
                            snapshot,
                            if (chat) JSONObject().put("direct", id)
                            else JSONObject().put("view", "intents"),
                        )
                        if (chat) activity.directSession(direct)
                        else activity.session(command, intent, null)
                        val live = requireNotNull(activity.liveConversation)
                        val state = live.unifiedHistory
                        assertEquals(!chat, state != null)
                        val reader = state?.reader ?: live.history
                        val page =
                            reader.document(
                                activity.api(),
                                listOf("run"),
                                JSONObject().put("run", archive),
                                listOf(command),
                            )
                        if (state != null) {
                            state.commands["run"] = command
                            state.publish(page)
                            live.historyReady = true
                            live.renderMessages()
                            live.viewport.showPreparedHistory()
                        } else live.applyHistory(page)
                    }
                    instrument.waitForIdleSync()
                    val liveHeap = mutableListOf<Long>()
                    val liveRss = mutableListOf<Long>()
                    fun sample() {
                        liveHeap += runtime.totalMemory() - runtime.freeMemory()
                        liveRss += rssKiB()
                    }
                    sample()
                    repeat(12) { revision ->
                        scenario.onActivity { activity ->
                            val live = requireNotNull(activity.liveConversation)
                            val seq = 1501L + revision
                            val change =
                                JSONObject()
                                    .put("next_after", seq)
                                    .put("latest_sequence", seq)
                                    .put(
                                        "entries",
                                        JSONArray()
                                            .put(
                                                conversationEntry(
                                                    "tail",
                                                    seq,
                                                    seq,
                                                    "Live $revision",
                                                )
                                            ),
                                    )
                            val state = live.unifiedHistory
                            if (state == null) {
                                live.history.push("run", change)
                                live.applyHistory(requireNotNull(live.history.cached()))
                            } else {
                                state.archiveChanged("run", change)
                                live.renderMessages()
                            }
                            val rows = state?.page?.messages ?: live.lastMessages
                            assertEquals(1501, rows.size)
                            assertEquals("Live $revision", rows.last().value.getString("text"))
                            assertTrue(live.scroll.childCount in 1..100)
                        }
                        instrument.waitForIdleSync()
                        sample()
                    }
                    Log.i(
                        "HistoryMemory",
                        "cycle=$cycle liveHeapBytes=$liveHeap liveRssKiB=$liveRss",
                    )
                    runtime.gc()
                    val used = runtime.totalMemory() - runtime.freeMemory()
                    samples += used
                    val rss = rssKiB()
                    Log.i(
                        "HistoryMemory",
                        "cycle=$cycle chat=$chat heap=$used pssKiB=${Debug.getPss()} rssKiB=$rss",
                    )
                }
            }
        } finally {
            vault.put("credentials", credentials)
        }
        // Compare like-for-like screens after warm-up; retaining the six prior archives alone
        // costs over 36 MiB, before JSON models, bitmaps or compositions.
        assertTrue(samples.toString(), samples[7] - samples[1] < 24L * 1024 * 1024)
        assertTrue(samples.toString(), samples[6] - samples[2] < 24L * 1024 * 1024)
    }
}
