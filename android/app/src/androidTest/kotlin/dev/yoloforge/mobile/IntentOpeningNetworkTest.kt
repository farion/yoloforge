package dev.yoloforge.mobile

import android.view.View
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** Exercises the actual card action, HTTP reader, UI delivery and first layout. */
class IntentOpeningNetworkTest : AppFlowFixture() {
    @Test fun intentCardLoadsTheCompleteDocumentAndSessionNavigation() {
        withDelayedFactory(FactoryFlow { factory, vault ->
            val sample = JSONObject(snapshot(false))
            sample.getJSONArray("server_capabilities").put("intent-history-input-v1")
            val intent = sample.getJSONArray("tickets").getJSONObject(0)
                .put("status", "target_main_confirmed").put("execution_command", "run")
                .put("revision", 31).put("key", "YOLO-739")
            val command = sample.getJSONArray("commands").getJSONObject(0)
                .put("created_unix_ms", 1)
                .put("agent_spec", JSONObject().put("role", "merger").put("prompt", "Factory prompt"))
            val context = JSONObject().put("intent", intent).put("commands", JSONArray().put(command))
                .put("streams", sample.getJSONArray("streams")).put("questions", JSONArray())
                .put("next_before", JSONObject.NULL)
            val archive = JSONObject(completedHistory("Vollständiger Verlauf geladen"))
                .put("next_before", JSONObject.NULL).put("more_newer", false)
            val document = JSONObject().put("context", context)
                .put("payload", JSONObject(intent.toString()).put("description", "## Auftrag\nKompatibilität entfernen"))
                .put("archives", JSONObject().put("run", archive))
                .put("settings", JSONObject()).put("inputs", JSONObject().put("entries", JSONArray()))
                .put("history", JSONObject().put("entries", JSONArray()))
            factory.reply(SNAPSHOT, 200, sample.toString())
            factory.reply("GET /v1/desktop/intents/intent/context?complete=true", 200, document.toString())
            factory.reply("GET /v1/desktop/intents/intent/context", 200, context.toString())
            factory.reply("GET /v1/commands/run/subagents", 200, JSONObject()
                .put("main_session_id", "ses_factory_run").put("entries", JSONArray())
                .put("shells", JSONArray()).toString())
            factory.reply("GET /v1/commands/run/archive/window?conversation=true", 200, archive.toString())
            factory.reply("GET /v1/tasks/intent/inputs", 200, "{\"entries\":[]}")
            factory.reply("GET /v1/tasks/intent/history", 200, "{\"entries\":[]}")
            vault.put("project-choice:" + factory.endpoint(), JSONObject().put("id", "demo"))
            click("Anmelden")
            click("Navigation öffnen")
            click("Intents")
            click("Testintent")
            waitLabel("Vollständiger Verlauf geladen")
            compose.awaitComposeIdle()
            instrument.runOnMainSync {
                assertTrue(Thread.getDefaultUncaughtExceptionHandler() is AppCrashHandler)
                val live = requireNotNull((activity as MainActivity).liveConversation)
                assertTrue(live.historyReady)
                assertEquals(View.VISIBLE, live.scroll.visibility)
                assertEquals("run", live.navigation.root)
                assertEquals("", live.intentReadError)
            }
            assertEquals(1, factory.count("GET /v1/desktop/intents/intent/context?complete=true"))
        })
    }
}
