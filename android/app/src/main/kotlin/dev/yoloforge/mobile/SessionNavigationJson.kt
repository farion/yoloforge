package dev.yoloforge.mobile

import org.json.JSONObject

internal fun JSONObject.toSessionFamilyPage() =
    SessionFamilyPage(
        mainSession = optString("main_session_id"),
        children =
            IntentFlow.records(optJSONArray("entries")).map {
                NativeChild(
                    it.optString("session_id"),
                    it.optString("title").ifBlank { "Subagent" },
                    NativeChildStatus.fromNative(it.optString("status")),
                    it.optLong("started_unix_ms").takeIf { time -> time > 0 },
                    it.optLong("ended_unix_ms").takeIf { time -> time > 0 },
                )
            },
        shells = IntentFlow.records(optJSONArray("shells")).map { it.toNativeShell() },
        count = optInt("count", Int.MIN_VALUE).takeUnless { it == Int.MIN_VALUE },
        working = optInt("working", Int.MIN_VALUE).takeUnless { it == Int.MIN_VALUE },
        next = optString("next_after").takeIf { it.isNotBlank() && it != "null" },
    )

internal fun JSONObject.toNativeShell() =
    NativeShell(
        optString("id"),
        optString("session_id"),
        optString("command"),
        optString("status"),
        optLong("revision"),
        optString("output"),
    )

internal fun SessionFamilyNavigation.merge(root: String, page: JSONObject) =
    merge(root, page.toSessionFamilyPage())

internal fun SessionFamilyNavigation.acceptsQuestion(row: JSONObject) =
    acceptsQuestion(row.optString("session_id"))
