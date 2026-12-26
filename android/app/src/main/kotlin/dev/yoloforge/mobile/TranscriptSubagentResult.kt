package dev.yoloforge.mobile

import org.json.JSONObject

internal object TranscriptSubagentResult {
    data class Result(val attributes: List<Pair<String, String>>, val body: String) {
        val metadata: String get() = attributes.filter { it.first != "kind" }
            .joinToString(" · ") { "${it.first}: ${it.second}" }
        val state: String? get() = attributes.find { it.first == "state" }?.second
    }

    fun parse(message: JSONObject): Result? {
        if (message.optString("type", message.optString("role")) !in listOf("synthetic", "user")) return null
        val texts = mutableListOf<String>()
        for (key in listOf("text", "content")) {
            val text = message.opt(key) as? String
            if (!text.isNullOrEmpty() && text !in texts) texts.add(text)
        }
        val parts = OpenCodeTranscript.nativeParts(message)
        if (parts != null) for (index in 0 until parts.length()) {
            val part = parts.optJSONObject(index) ?: return null
            if (part.optString("type") != "text") return null
            val text = part.opt("text") as? String ?: return null
            if (text.isNotEmpty() && text !in texts) texts.add(text)
        }
        val text = texts.singleOrNull() ?: return null
        var rest = text.trim().takeIf { it.startsWith("<background-result ") }
            ?.removePrefix("<background-result ") ?: return null
        val attributes = mutableListOf<Pair<String, String>>()
        while (true) {
            rest = rest.trimStart()
            if (rest.startsWith(">")) {
                val body = rest.substring(1).takeIf { it.endsWith("</background-result>") }
                    ?.removeSuffix("</background-result>") ?: return null
                if (attributes.none { it.first == "kind" && it.second == "subagent" }) return null
                return Result(attributes, body.trim('\r', '\n'))
            }
            val equals = rest.indexOf('=').takeIf { it >= 0 } ?: return null
            val key = rest.substring(0, equals).trimEnd()
            if (key.isEmpty() || key.any { !it.isLetterOrDigit() && it != '-' && it != '_' }) return null
            val attr = rest.substring(equals + 1).trimStart()
            val quote = attr.firstOrNull()?.takeIf { it == '"' || it == '\'' } ?: return null
            val end = attr.indexOf(quote, 1).takeIf { it >= 0 } ?: return null
            attributes.add(key to attr.substring(1, end))
            rest = attr.substring(end + 1)
        }
    }
}
