package dev.yoloforge.mobile

import org.json.JSONObject

/** Preview is display-only; full prompt consumers must receive detail data. */
internal object IntentText {
    fun hasPrompt(intent: JSONObject): Boolean =
        if (intent.has("has_prompt")) intent.optBoolean("has_prompt") else !intent.isNull("prompt")

    fun preview(intent: JSONObject): String =
        if (intent.has("preview")) IntentFlow.field(intent, "preview") else prompt(intent)

    fun prompt(intent: JSONObject): String {
        if (intent.has("preview")) return ""
        val prompt = IntentFlow.field(intent, "prompt")
        if (prompt.trim { it <= ' ' }.isNotEmpty()) return prompt
        val description = IntentFlow.field(intent, "description")
        return if (description.trim { it <= ' ' }.isEmpty()) IntentFlow.field(intent, "title")
        else description
    }

    fun title(intent: JSONObject): String {
        val title = IntentFlow.field(intent, "intent_title")
        if (title.isNotEmpty()) return title
        if (!hasPrompt(intent)) {
            val technicalTitle = IntentFlow.field(intent, "title")
            if (technicalTitle.isNotEmpty()) return technicalTitle
        }
        return "Intent wird bearbeitet..."
    }
}
