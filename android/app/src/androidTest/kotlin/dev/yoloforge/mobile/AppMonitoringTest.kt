package dev.yoloforge.mobile

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AppMonitoringTest : AppFlowFixture() {
    @Test
    fun componentLogFiltersAndLoadsOlderAndLiveEntries() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val runner = "870ec41a-9099-4bba-af29-c02753bdc6c2"
                val other = "870ec41a-9099-4bba-af29-c02753bdc6c3"
                factory.reply(
                    SNAPSHOT,
                    200,
                    JSONObject(snapshot(false))
                        .put(
                            "runners",
                            JSONArray()
                                .put(JSONObject().put("id", runner).put("name", "Test-Runner"))
                                .put(JSONObject().put("id", other).put("name", "Zweiter Runner")),
                        )
                        .toString(),
                )
                val history = "GET /v1/events/history"
                val live = "GET /v1/events?after=12"
                val scheduling = logEvent(10, "command.created", "planung", runner, "pending")
                val accepted = logEvent(11, "command.updated", "ausführung", runner, "accepted")
                val failed = logEvent(12, "command.updated", "zweiter-lauf", other, "failed")
                factory.reply(
                    history,
                    200,
                    "{\"events\":[" +
                        scheduling +
                        "," +
                        accepted +
                        "," +
                        failed +
                        "],\"next_before\":10}",
                )
                factory.reply(
                    history + "?before=10",
                    200,
                    "{\"events\":[" +
                        logEvent(9, "question.created", "alt", runner, "") +
                        "],\"next_before\":null}",
                )
                factory.reply(live, 503, "{}")
                click("Anmelden")
                click("Navigation öffnen")
                assertFalse(controlExists("Diagnose"))
                click("Log")
                val first =
                    compose.waitForTextContaining(
                        "[Runner · Zweiter Runner]  Auftrag fehlgeschlagen"
                    )
                val second =
                    compose.waitForTextContaining(
                        "[Runner · Test-Runner]  Auftrag angenommen · run_agent · starting · ausführung"
                    )
                compose.waitForTextContaining("[Factory]  Auftrag eingeplant")
                assertTrue(first[1] < second[1])
                click("Aktualisieren")
                compose.waitForTextContaining("[GUI]  GET /v1/events · HTTP 503")
                chooseLogSource("GUI", "GUI")
                compose.waitForTextContaining("[GUI]  GET /v1/events · HTTP 503")
                assertFalse(compose.hasText("Ältere Einträge laden"))
                assertNoLogLine("Auftrag eingeplant")
                chooseLogSource("Test-Runner", "Runner · Test-Runner")
                compose.waitForTextContaining("[Runner · Test-Runner]  Auftrag angenommen")
                assertNoLogLine("Zweiter Runner")
                assertNoLogLine("Auftrag eingeplant")
                assertNoLogLine("HTTP 503")
                chooseLogSource("Factory", "Factory")
                compose.waitForTextContaining("[Factory]  Auftrag eingeplant")
                compose.clickText("Ältere Einträge laden")
                compose.waitForTextContaining("[Factory]  question.created · starting · alt")
                assertFalse(compose.hasText("Ältere Einträge laden"))
                assertEquals(1, factory.count(history + "?before=10").toLong())
                factory.reply(
                    live,
                    200,
                    "{\"events\":[" +
                        logEvent(13, "command.created", "live", runner, "pending") +
                        "],\"next_cursor\":13}",
                )
                factory.reply("GET /v1/events?after=13", 200, "{\"events\":[],\"next_cursor\":13}")
                compose.waitForTextContaining(
                    "[Factory]  Auftrag eingeplant · run_agent · starting · live"
                )
                compose.waitForTextContaining("question.created · starting · alt")
            }
        )
    }

    @Test
    fun infrastructureUpdatesObservationsWithoutLeavingTheList() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val before =
                    JSONObject(snapshot(false))
                        .put("server_version", "1.2.3")
                        .put("protocol_version", 1)
                factory.reply(SNAPSHOT, 200, before.toString())
                val clients = "GET /v1/desktop/clients"
                factory.reply(clients, 200, "[]")
                click("Anmelden")
                click("Navigation öffnen")
                click("Infrastructure")
                waitLabel("Factory-Server")
                waitLabel("v1.2.3 · Protokoll 1")
                waitLabel("Dieses Gerät")
                val desktop =
                    JSONObject()
                        .put("id", "test:desktop")
                        .put("name", "Desktop-Testclient")
                        .put("ip", "192.0.2.5")
                        .put("observed_unix_ms", System.currentTimeMillis())
                        .put("protocol_version", 1)
                factory.reply(clients, 200, JSONArray().put(desktop).toString())
                factory.reply(SNAPSHOT, 200, before.put("server_version", "1.2.4").toString())
                waitLabel("v1.2.4 · Protokoll 1")
                val client = waitLabel("Desktop-Testclient")
                assertLabel("192.0.2.5")
                assertLabel("Infrastructure")
                compose.clickAction("Desktop-Testclient")
                waitLabel("Client")
                assertFalse(controlExists("Navigation öffnen"))
                click("Zurück")
                waitLabel("Desktop-Testclient")
                waitLabel("Infrastructure")
            }
        )
    }
}
