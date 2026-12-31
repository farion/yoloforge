package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentDetailOpeningNetworkTest : AppFlowFixture() {
    @Test
    fun modernDetailsRetryTheCompleteDocumentAndPublishNoPartialHistory() {
        withDelayedFactory(
            FactoryFlow { factory, _ ->
                val sample = JSONObject(snapshot(false))
                sample.getJSONArray("server_capabilities").put("intent-history-input-v1")
                val ticket = sample.getJSONArray("tickets").getJSONObject(0)
                val id = ticket.getString("id")
                val host = activity as MainActivity
                val route = "GET /v1/desktop/intents/$id/context?complete=true"
                val document =
                    JSONObject()
                        .put(
                            "context",
                            JSONObject()
                                .put("intent", ticket)
                                .put("commands", sample.getJSONArray("commands"))
                                .put("streams", sample.getJSONArray("streams"))
                                .put("questions", JSONArray()),
                        )
                        .put(
                            "payload",
                            JSONObject(ticket.toString()).put("prompt", "Voller Auftrag"),
                        )
                        .put("settings", JSONObject())
                        .put("inputs", JSONObject().put("entries", JSONArray()))
                        .put(
                            "history",
                            JSONObject()
                                .put(
                                    "entries",
                                    JSONArray()
                                        .put(JSONObject().put("message", "Neuester Eintrag"))
                                        .put(JSONObject().put("message", "Ältester Eintrag")),
                                ),
                        )
                factory.reply(SNAPSHOT, 200, sample.toString())
                click("Anmelden")
                waitLabel("Overview")
                factory.reply(route, 503, "{}")
                instrument.runOnMainSync { host.intentDetails(ticket) }
                compose.waitForText("Verlauf konnte nicht geladen werden. Factory HTTP 503")
                assertFalse(compose.hasText("Neuester Eintrag"))
                factory.hold(route, 200, document.toString()).use { history ->
                    compose.clickText("Erneut versuchen")
                    history.await()
                    compose.assertLoadingOverlayReason(
                        host,
                        "Der Intent-Verlauf wird gerade geladen.",
                    )
                    assertFalse(compose.hasText("Voller Auftrag"))
                    assertFalse(compose.hasText("Neuester Eintrag"))
                }
                compose.waitForText("Voller Auftrag")
                compose.waitForText("Neuester Eintrag")
                compose.waitForText("Ältester Eintrag")
                compose.assertControlAbsent("Ältere Einträge laden")
                compose.assertControlAbsent("Verlauf laden")
                assertEquals(2, factory.count(route))
                assertEquals(0, factory.count("GET /v1/desktop/intents/$id/context"))
                assertEquals(0, factory.count("GET /v1/tasks/$id/history"))
                assertEquals(0, factory.count("GET /v1/tasks/$id/models"))
            }
        )
    }
}
