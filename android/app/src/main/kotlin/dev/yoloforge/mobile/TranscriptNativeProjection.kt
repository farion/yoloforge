package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Snapshot-only recognition. Unknown extensions must not collapse into an empty-step label. */
internal object TranscriptNativeProjection {
    fun string(value: JSONObject?, key: String): String = value?.opt(key) as? String ?: ""

    fun executionFinished(command: JSONObject?): Boolean {
        if (command == null) return false
        if (command.optString("state") in listOf("succeeded", "failed")) return true
        return command.optJSONObject("agent_progress")?.optString("phase") in
            listOf("succeeded", "failed", "interrupted")
    }

    fun nativeParts(message: JSONObject): JSONArray? =
        message.optJSONArray("content") ?: message.optJSONArray("parts")

    fun emptyTextPart(part: JSONObject?): Boolean =
        part != null && part.length() == 2 && part.opt("type") == "text" && part.opt("text") == ""

    fun activityTurnComplete(message: JSONObject?): Boolean {
        if (message == null) return false
        val role = message.optString("type", message.optString("role"))
        if (role == "idle")
            return message.optString("outcome") in listOf("succeeded", "failed", "interrupted")
        if (role != "assistant") return false
        if (activityTurnComplete(message.optJSONObject("_factory_turn_marker"))) return true
        var text =
            !TextPolicy.blank(string(message, "text")) ||
                !TextPolicy.blank(string(message, "content"))
        val parts = nativeParts(message)
        if (parts != null)
            for (index in 0 until parts.length()) {
                val part = parts.optJSONObject(index)
                if (
                    part != null &&
                        part.optString("type") == "text" &&
                        !TextPolicy.blank(string(part, "text"))
                )
                    text = true
            }
        if (
            text &&
                message.isNull("error") &&
                message.optString("finish") != "error" &&
                TranscriptFooterProjection.footer(message).isNotEmpty()
        )
            return true
        return message.optJSONObject("time")?.opt("completed") is Number &&
            message.optString("finish") in listOf("stop", "length", "content-filter", "error")
    }

    fun modelSwitch(message: JSONObject, accesses: JSONArray? = null): String? {
        val time = message.optJSONObject("time")
        if (
            message.opt("type") != "model-switched" ||
                message.opt("id") !is String ||
                !knownFields(
                    message,
                    Any::class.java,
                    "id",
                    "type",
                    "model",
                    "previous",
                    "time",
                    "metadata",
                ) ||
                !knownFields(time, Number::class.java, "created") ||
                time?.opt("created") !is Number ||
                message.has("metadata") && message.optJSONObject("metadata")?.length() != 0
        )
            return null
        fun label(model: JSONObject?): String? {
            if (!knownFields(model, String::class.java, "id", "providerID", "variant")) return null
            val id =
                string(model, "id").ifEmpty {
                    return null
                }
            val provider =
                string(model, "providerID").ifEmpty {
                    return null
                }
            val variant = string(model, "variant")
            val selection = JSONObject().put("model_id", id).put("providerID", provider)
            return ModelLabels.label(selection, "providerID", accesses) +
                if (variant.isEmpty()) "" else " · $variant"
        }
        val current = label(message.optJSONObject("model")) ?: return null
        return if (message.has("previous")) {
            val previous = label(message.optJSONObject("previous")) ?: return null
            "$previous → $current"
        } else current
    }

    fun emptyAssistantModel(message: JSONObject): String? {
        val model = message.optJSONObject("model")
        val time = message.optJSONObject("time")
        val content = message.optJSONArray("content")
        if (
            message.opt("type") != "assistant" ||
                !knownFields(
                    message,
                    Any::class.java,
                    "id",
                    "type",
                    "agent",
                    "model",
                    "content",
                    "time",
                    "snapshot",
                ) ||
                message.opt("id") !is String ||
                message.opt("agent") !is String ||
                !knownFields(model, String::class.java, "id", "providerID", "variant") ||
                model?.opt("providerID") !is String ||
                !knownFields(
                    time,
                    Number::class.java,
                    "created",
                    "firstToken",
                    "streamed",
                    "completed",
                ) ||
                time?.opt("created") !is Number ||
                message.has("snapshot") &&
                    !knownFields(
                        message.optJSONObject("snapshot"),
                        String::class.java,
                        "start",
                        "end",
                    ) ||
                content == null
        )
            return null
        for (index in 0 until content.length()) if (!emptyTextPart(content.optJSONObject(index)))
            return null
        return string(model, "id").ifEmpty { null }
    }

    fun plainAssistantText(message: JSONObject): String {
        val text = StringBuilder(string(message, "text"))
        for (part in IntentFlow.records(nativeParts(message))) {
            if (part.optString("type") != "text") return ""
            if (text.isNotEmpty()) text.append('\n')
            text.append(string(part, "text"))
        }
        return TextPolicy.trim(text.toString())
    }

    private fun knownFields(value: JSONObject?, type: Class<*>, vararg keys: String): Boolean =
        value != null &&
            value.keys().asSequence().all { it in keys && type.isInstance(value.opt(it)) }
}
