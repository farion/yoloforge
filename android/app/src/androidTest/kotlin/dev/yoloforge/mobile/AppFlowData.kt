package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

internal fun demo(paused: Boolean): JSONObject {
    return JSONObject(
            "{\"id\":\"demo\",\"name\":\"Testprojekt\",\"revision\":1," +
                "\"repository\":\"factory:managed\",\"base_branch\":\"main\"}"
        )
        .put("paused", paused)
}

internal fun snapshot(paused: Boolean): String {
    return JSONObject(
            ("{\"streams\":[{\"id\":\"stream\",\"project_id\":\"demo\",\"goal\":\"Testsession\"}]," +
                "\"commands\":[{\"id\":\"run\",\"stream_id\":\"stream\",\"kind\":\"run_agent\",\"state\":\"succeeded\"}]," +
                "\"tickets\":[{\"id\":\"intent\",\"project_id\":\"demo\",\"status\":\"backlog\",\"prompt\":\"Testintent\",\"intent_title\":\"Testintent\"}]}")
        )
        .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
        .put("projects", JSONArray().put(demo(paused)))
        .toString()
}

internal fun questionToolFixture(): JSONObject {
    return JSONObject(
        """
        {"id":"tool-question","command_id":"run","state":"pending","revision":1,"external":{"kind":"form",
          "payload":{"title":"Questions","metadata":{"kind":"question","tool":{"messageID":"tool","id":"call"}},
            "fields":[{"key":"q0","type":"string","description":"Wie soll es weitergehen?","custom":true,
              "options":[{"value":"yes","label":"Zeitnah umsetzen"},{"value":"no","label":"Nicht umsetzen"}]}]}}}

        """
            .trimIndent()
    )
}

internal fun archiveReply(next: Long, hasEntry: Boolean): String {
    return "{\"status\":{\"revision\":7,\"final_scan_complete\":true},\"next_after\":" +
        next +
        ",\"entries\":" +
        (if (hasEntry) "[{}]" else "[]") +
        "}"
}

internal fun conversationEntry(
    id: String?,
    sequence: Long,
    created: Long,
    text: String?,
): JSONObject {
    return JSONObject()
        .put("sequence", sequence)
        .put(
            "message",
            JSONObject()
                .put("id", id)
                .put("type", "assistant")
                .put("text", text)
                .put("time", JSONObject().put("created", created)),
        )
}

internal fun completedHistory(text: String?): String {
    return JSONObject()
        .put("next_after", 1)
        .put("latest_sequence", 1)
        .put("status", JSONObject().put("final_scan_complete", true))
        .put("entries", JSONArray().put(conversationEntry("result", 1, 1, text)))
        .toString()
}

internal fun replyConversationEntry(factory: DelayedFactory, window: String?, sequence: Int) {
    factory.reply(
        window + "&after=" + sequence,
        200,
        JSONObject().put("next_after", sequence).put("entries", JSONArray()).toString(),
    )
    factory.reply(
        window + "&after=" + (sequence - 1),
        200,
        JSONObject()
            .put("next_after", sequence)
            .put(
                "entries",
                JSONArray()
                    .put(
                        conversationEntry(
                            "row-" + sequence,
                            sequence.toLong(),
                            sequence.toLong(),
                            "Antwort " + sequence,
                        )
                    ),
            )
            .toString(),
    )
}

internal fun logEvent(
    sequence: Int,
    kind: String?,
    item: String?,
    runner: String?,
    state: String?,
): String {
    return JSONObject()
        .put("sequence", sequence)
        .put("created_unix_ms", sequence * 60000L)
        .put("kind", kind)
        .put("aggregate_id", item)
        .put(
            "payload",
            JSONObject()
                .put("kind", "run_agent")
                .put("state", state)
                .put("runner_id", runner)
                .put("agent_progress", JSONObject().put("phase", "starting")),
        )
        .toString()
}
