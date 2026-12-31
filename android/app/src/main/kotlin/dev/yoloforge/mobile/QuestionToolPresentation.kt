package dev.yoloforge.mobile

import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.records
import org.json.JSONObject

/** Only fully understood shapes get specialized presentation; unknown tool data stays generic. */
internal object QuestionToolPresentation {
    fun prompts(part: JSONObject): List<JSONObject> {
        val input = child(child(part, "state"), "input") ?: child(part, "input")
        return records(input?.optJSONArray("questions"))
    }

    fun archivedText(part: JSONObject): String =
        prompts(part)
            .map {
                val question = field(it, "question")
                if (TextPolicy.blank(question)) field(it, "header") else question
            }
            .filter { !TextPolicy.blank(it) }
            .joinToString("\n\n")

    fun presentationPrompts(part: JSONObject): List<JSONObject> {
        if (part.optString("name", part.optString("tool")) != "question") return emptyList()
        val input =
            child(child(part, "state"), "input") ?: child(part, "input") ?: return emptyList()
        val prompts = input.optJSONArray("questions") ?: return emptyList()
        if (input.length() != 1) return emptyList()
        val result = ArrayList<JSONObject>()
        for (i in 0 until prompts.length()) {
            val prompt = prompts.optJSONObject(i) ?: return emptyList()
            if (
                prompt.opt("question") !is String ||
                    prompt.has("header") && prompt.opt("header") !is String ||
                    prompt.optJSONArray("options") == null
            )
                return emptyList()
            if (
                prompt.keys().asSequence().any {
                    it !in setOf("header", "question", "options", "multiple", "custom")
                }
            )
                return emptyList()
            for (key in listOf("multiple", "custom")) if (
                prompt.has(key) && prompt.opt(key) !is Boolean
            )
                return emptyList()
            for (option in records(prompt.getJSONArray("options"))) {
                if (
                    option.opt("label") !is String ||
                        option.has("description") && option.opt("description") !is String ||
                        option.keys().asSequence().any { it !in setOf("label", "description") }
                )
                    return emptyList()
            }
            // records() skips malformed items; a specialized renderer must not skip any.
            if (
                records(prompt.getJSONArray("options")).size !=
                    prompt.getJSONArray("options").length()
            )
                return emptyList()
            result.add(prompt)
        }
        return result
    }

    fun presentationAnswers(part: JSONObject, count: Int): List<List<String>>? {
        val answers =
            child(child(part, "state"), "metadata")?.optJSONArray("answers") ?: return null
        if (answers.length() != count) return null
        val result = ArrayList<List<String>>()
        for (i in 0 until count) {
            val answer = answers.optJSONArray(i) ?: return null
            val values = ArrayList<String>()
            for (j in 0 until answer.length()) {
                val value = answer.opt(j) as? String ?: return null
                values.add(value)
            }
            result.add(values)
        }
        return result
    }
}
