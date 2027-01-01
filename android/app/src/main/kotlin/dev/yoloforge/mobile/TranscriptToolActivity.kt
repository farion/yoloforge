package dev.yoloforge.mobile

import android.content.Context
import dev.yoloforge.mobile.OpenCodeTranscript.Activity
import dev.yoloforge.mobile.OpenCodeTranscript.ToolKey
import dev.yoloforge.mobile.TranscriptNativeProjection.nativeParts
import dev.yoloforge.mobile.TranscriptNativeProjection.string
import java.util.regex.Pattern
import org.json.JSONObject

internal fun activityHeading(context: Context, group: List<Activity>): String {
    val commands = group.count { it.kind == "command" }
    val instructions = group.count { it.kind == "instruction" }
    val tools = group.size - commands - instructions
    return buildList {
            fun count(resource: Int, n: Int) {
                if (n > 0) add(context.resources.getQuantityString(resource, n, n.toLong()))
            }
            count(R.plurals.open_code_commands, commands)
            count(R.plurals.open_code_tools, tools)
            count(R.plurals.open_code_instructions, instructions)
        }
        .joinToString(", ")
}

internal fun TranscriptRows.activities(
    key: String,
    group: List<Activity>,
    expanded: MutableSet<String>,
    dialog: ((ToolKey, Activity) -> Unit)?,
) {
    val keys = group.map { "activity/${it.key}" }
    val entry =
        defer(key, null) {
            TranscriptDisclosure(
                    context,
                    activityHeading(context, group),
                    false,
                    key,
                    group,
                    expanded,
                    null,
                    false,
                    expandedChanged = { expansionChanged?.invoke() },
                ) {}
                .apply { tag = key }
        }
    entry.children = {
        // Resolve after the complete turn, including background results and idle markers.
        entry.content = group.map { it.value } to group.any { it.running() }
        if (keys.none { it in expanded }) emptyList()
        else
            group.mapIndexed { index, activity ->
                TranscriptRows.Block(
                    "${entry.key}/tool/$index",
                    Triple(activity.value, activity.running(), activity.background?.result?.value),
                ) {
                    ToolCardView.create(context, activity, FactoryStyle.CELL, dialog)
                }
            }
    }
}

private val shellResult =
    Pattern.compile(
        "(?s)^<background-result\\s+([^>]*?\\bkind=(?:\"shell\"|'shell'))\\s+[^>]*?\\bcommand=([\"'])(.*?)\\2>\\s*(.*?)\\s*</background-result>$"
    )

internal fun ToolKey.resolve(value: JSONObject): Activity? {
    if (index < 0) return commandActivity(value, message)
    val parts = nativeParts(value) ?: return null
    var part = parts.optJSONObject(index)
    if (isTool(part) && (id.isEmpty() || id == callId(requireNotNull(part)))) {
        return toolActivity(requireNotNull(part), message, index)
    }
    if (id.isNotEmpty())
        for (candidate in 0 until parts.length()) {
            part = parts.optJSONObject(candidate)
            if (isTool(part) && id == callId(requireNotNull(part)))
                return toolActivity(requireNotNull(part), message, candidate)
        }
    return null
}

internal fun commandActivity(message: JSONObject, key: String): Activity? {
    val role = message.optString("type", message.optString("role"))
    val selection = ToolKey(key, -1, "")
    if (role == "shell") {
        val output = message.opt("output")
        return Activity(
            "command",
            message,
            string(message, "command"),
            if (output is JSONObject) string(output, "output") else string(message, "output"),
            key,
            selection,
        )
    }
    if (role == "synthetic") {
        val text =
            string(message, "text").ifEmpty {
                val parts = nativeParts(message)
                if (parts?.length() == 1) parts.optJSONObject(0)?.optString("text").orEmpty()
                else ""
            }
        val match = shellResult.matcher(TextPolicy.trim(text))
        if (match.matches())
            return Activity(
                "command",
                message,
                requireNotNull(match.group(3)),
                match.group(4),
                key,
                selection,
            )
    }
    return CompactToolCall.instructionActivity(message, key)
}

private fun isTool(part: JSONObject?): Boolean =
    part != null &&
        part.optString("type") in
            listOf("tool", "tool-call", "tool_call", "tool-result", "tool_result")

private fun callId(part: JSONObject): String {
    for (key in listOf("callId", "callID", "id")) {
        val id = string(part, key)
        if (id.isNotEmpty()) return id
    }
    return ""
}

internal fun toolActivity(part: JSONObject, key: String, index: Int): Activity =
    Activity(
        if (TranscriptToolHeading.shell(TranscriptToolHeading.name(part))) "command" else "tool",
        part,
        "",
        null,
        "$key/$index",
        ToolKey(key, index, callId(part)),
    )
