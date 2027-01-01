package dev.yoloforge.mobile

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ArchivedIntentDeletionTest : AppFlowFixture() {
    @Test
    fun confirmedDeletionLeavesTheArchiveDetailWithoutReadingTheDeletedIntent() {
        withDelayedFactory(
            FactoryFlow { factory, vault ->
                val sample = JSONObject(snapshot(false))
                sample
                    .getJSONArray("server_capabilities")
                    .put("intent-history-input-v1")
                    .put("delete-intent-v2")
                val intent =
                    sample
                        .getJSONArray("tickets")
                        .getJSONObject(0)
                        .put("status", "cancelled")
                        .put("execution_command", "run")
                val context =
                    JSONObject()
                        .put("intent", intent)
                        .put("commands", sample.getJSONArray("commands"))
                        .put("streams", sample.getJSONArray("streams"))
                        .put("questions", JSONArray())
                val entries = JSONObject().put("entries", JSONArray())
                val archive = JSONObject(completedHistory("Archivierter Verlauf"))
                val document =
                    JSONObject()
                        .put("context", context)
                        .put("payload", intent)
                        .put("settings", JSONObject())
                        .put("archives", JSONObject().put("run", archive))
                        .put("history", entries)
                        .put("inputs", entries)
                val contextRoute = "GET /v1/desktop/intents/intent/context"
                val documentRoute = "$contextRoute?complete=true"
                val inputsRoute = "GET /v1/tasks/intent/inputs"
                val historyRoute = "GET /v1/tasks/intent/history"
                val deleteRoute = "DELETE /v1/tasks/intent/intent"
                factory.reply(documentRoute, 200, document.toString())
                factory.reply(contextRoute, 200, context.toString())
                factory.reply(inputsRoute, 200, entries.toString())
                factory.reply(historyRoute, 200, entries.toString())
                factory.reply(SNAPSHOT, 200, sample.toString())
                vault.put("project-choice:${factory.endpoint()}", JSONObject().put("id", "demo"))

                click("Anmelden")
                waitLabel("Overview")
                click("Navigation öffnen")
                click("Intents")
                click("Archiv (1)")
                compose.clickAction("Testintent")
                waitLabel("Archivierter Verlauf")
                compose.clickAction("OpenCode-Aktionen")
                compose.clickText("Intent löschen")

                val reads = listOf(documentRoute, contextRoute, inputsRoute, historyRoute)
                val before: List<Int>
                factory.hold(deleteRoute, 200, intent.toString()).use { deletion ->
                    compose.clickText("Löschen")
                    deletion.await()
                    assertNotNull(JSONObject(requireNotNull(deletion.body)).getString("request_id"))
                    before = reads.map(factory::count)
                    for (route in reads) factory.reply(route, 404, "{}")
                    factory.reply(SNAPSHOT, 200, sample.put("tickets", JSONArray()).toString())
                }

                compose.waitForText("Keine Intents in dieser Ansicht.")
                instrument.runOnMainSync {
                    val host = activity as MainActivity
                    assertEquals(IntentFlow.ARCHIVE, host.intentBucket)
                    assertNull(host.openTicket)
                    assertNull(host.liveConversation)
                }
                assertEquals(before, reads.map(factory::count))
                assertEquals(1, factory.count(deleteRoute))
                assertNull(vault.get("pending"))
            }
        )
    }
}
