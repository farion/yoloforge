package dev.yoloforge.mobile

import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.records
import org.json.JSONArray
import org.json.JSONObject

/** Question-tool semantics, independent of the screen and answer transport. */
internal data class OpenCodeQuestion(
    val row: JSONObject,
    val payload: JSONObject?,
    val fields: List<JSONObject>,
) {
    fun id(): String = row.optString("id")

    fun command(): String = row.optString("command_id")

    fun beforeSource(): Boolean = field(child(payload, "metadata"), "kind") == "websearch.provider"

    fun version(): String = "${id()}:${row.optLong("revision")}"

    fun automaticAnswerDetails(): Pair<String, String>? {
        if (row.isNull("answer") || IntentFlow.factoryHandoff(row)) return null
        val note = row.optString("orchestration_note")
        val prefix = "answer queued: "
        if (!note.startsWith(prefix)) return null
        val reason = note.removePrefix(prefix).trim().takeIf { it.isNotEmpty() } ?: return null
        return Pair(
            if (reason.startsWith("approved project FAQ ")) "Factory" else "Orchestrator",
            reason,
        )
    }

    fun text(): String {
        val lines = fields.map(::questionText).filter { !TextPolicy.blank(it) }
        return if (lines.isEmpty()) payload?.optString("title", "Rückfrage") ?: "Rückfrage"
        else lines.joinToString("\n\n")
    }

    fun answerText(answer: JSONObject?): String {
        if (answer == null) return ""
        val lines = ArrayList<String>()
        for (schema in fields) {
            val key = schema.optString("key")
            val title = field(schema, "title")
            val selected = answer.optJSONArray(key)
            val values =
                when {
                    selected != null ->
                        (0 until selected.length()).map {
                            optionLabel(schema, selected.optString(it))
                        }
                    !answer.isNull(key) -> listOf(optionLabel(schema, answer.optString(key)))
                    else -> emptyList()
                }
            if (values.isNotEmpty()) {
                lines.add(
                    (if (fields.size > 1 && !TextPolicy.blank(title)) "$title: " else "") +
                        values.joinToString(", ")
                )
            }
        }
        return lines.joinToString("\n")
    }

    fun matchesPart(part: JSONObject): Boolean =
        part.optString("name", part.optString("tool")) == "question" &&
            (identifiesPart(part) || matchesPrompts(part))

    fun identifiesPart(part: JSONObject): Boolean {
        val source = child(payload, "source")
        val state = child(part, "state")
        val input = child(state, "input") ?: child(part, "input")
        val call = field(child(child(payload, "metadata"), "tool"), "id")
        val formId = field(child(row, "external"), "external_id")
        val sourceCall = if (field(source, "type") == "tool") field(source, "id") else ""
        val ids = listOf(field(part, "id"), field(part, "callID"))
        return call.isNotEmpty() && call in ids ||
            sourceCall.isNotEmpty() && sourceCall in ids ||
            formId.isNotEmpty() &&
                (formId in ids ||
                    formId == field(input, "id") ||
                    formId == field(child(state, "metadata"), "formID"))
    }

    fun matchesPrompts(part: JSONObject): Boolean {
        val prompts = QuestionToolPresentation.prompts(part)
        if (prompts.isEmpty() || prompts.size != fields.size) return false
        return prompts.indices.all {
            val body = field(fields[it], "description")
            !TextPolicy.blank(body) && body == field(prompts[it], "question")
        }
    }

    data class Placement(val index: Int, val before: Boolean)

    fun placement(rows: List<ConversationHistory.Message>): Placement =
        QuestionPlacement.resolve(this, rows)

    class Reply(val question: OpenCodeQuestion, draft: JSONObject?) {
        val choices = ArrayList<Choice>()
        val images = ArrayList<JSONObject>()
        var index = 0

        init {
            var storedFields = child(draft, "fields")
            if (storedFields != null && draft?.optInt("version") == 1)
                images.addAll(records(draft.optJSONArray("images")))
            else storedFields = draft
            val saved = question.row.optJSONObject("answer")
            for (field in question.fields) {
                val key = field.optString("key")
                val value =
                    if (saved != null && saved.has(key)) saved.opt(key) else field.opt("default")
                choices.add(Choice(field, value, child(storedFields, key)))
            }
        }

        fun multi(): Boolean = choices.size > 1

        fun review(): Boolean = index == choices.size

        fun active(): Choice? = if (review()) null else choices[index]

        fun ready(): Boolean =
            choices.all { it.valid() || multi() && !it.required() && !it.started() }

        fun answer(): JSONObject =
            JSONObject().also { result ->
                for (choice in choices) if (choice.valid()) result.put(choice.key(), choice.value())
            }

        fun draft(): JSONObject {
            val fields = JSONObject()
            for (choice in choices) {
                fields.put(
                    choice.key(),
                    JSONObject()
                        .put("selected", JSONArray(choice.selected))
                        .put("own", choice.own)
                        .put("text", choice.text),
                )
            }
            return JSONObject()
                .put("version", 1)
                .put("fields", fields)
                .put("images", JSONArray(images))
        }
    }

    class Choice(val schema: JSONObject, value: Any?, draft: JSONObject?) {
        val options = records(schema.optJSONArray("options"))
        val selected = LinkedHashSet<String>()
        var own = false
        var text = ""

        init {
            when {
                draft != null -> {
                    val values = draft.optJSONArray("selected")
                    if (values != null)
                        for (i in 0 until values.length()) selected.add(values.optString(i))
                    own = draft.optBoolean("own")
                    text = draft.optString("text")
                }
                value is String -> {
                    if (options.isEmpty() || schema.optBoolean("custom") && !offered(value)) {
                        own = options.isNotEmpty()
                        text = value
                    } else selected.add(value)
                }
                value is JSONArray -> {
                    for (i in 0 until value.length()) {
                        val item = value.optString(i)
                        if (offered(item)) selected.add(item)
                        else if (schema.optBoolean("custom")) {
                            own = true
                            text = item
                        }
                    }
                }
            }
        }

        fun key(): String = schema.optString("key")

        fun title(): String = schema.optString("title", key())

        fun required(): Boolean = schema.optBoolean("required")

        fun editable(): Boolean = own || !multiple(schema) && options.isEmpty()

        fun started(): Boolean =
            own || selected.isNotEmpty() || !TextPolicy.blank(text) && options.isEmpty()

        fun offered(value: String): Boolean = options.any { it.optString("value") == value }

        fun select(value: String) {
            if (multiple(schema)) {
                if (!selected.remove(value)) selected.add(value)
            } else {
                selected.clear()
                selected.add(value)
                own = false
            }
        }

        fun value(): Any {
            if (!multiple(schema)) return if (editable()) text else selected.firstOrNull() ?: ""
            val values = LinkedHashSet(selected)
            if (own && !TextPolicy.blank(text)) values.add(text)
            return JSONArray(values)
        }

        fun valid(): Boolean {
            val value = value()
            if (value is JSONArray) {
                return value.length() > 0 &&
                    value.length() >= schema.optLong("minItems", 0) &&
                    value.length() <= schema.optLong("maxItems", Long.MAX_VALUE)
            }
            val text = value as String
            val length = text.codePointCount(0, text.length)
            return !TextPolicy.blank(text) &&
                length >= schema.optLong("minLength", 0) &&
                length <= schema.optLong("maxLength", Long.MAX_VALUE)
        }

        fun preview(): String {
            val value = value()
            if (value is String) return if (editable()) value else optionLabel(schema, value)
            val values = value as JSONArray
            return (0 until values.length()).joinToString(", ") {
                optionLabel(schema, values.optString(it))
            }
        }

        fun editorText(): String = if (editable()) text else preview()
    }

    companion object {
        fun description(payload: JSONObject): String {
            val description = field(payload, "description")
            if (description.isNotBlank()) return description
            val metadata = child(payload, "metadata")
            return if (field(metadata, "kind") == "mcp-elicitation") field(metadata, "message")
            else ""
        }

        fun isOpen(row: JSONObject?): Boolean {
            if (row == null || IntentFlow.factoryHandoff(row)) return false
            return row.optString("state") == "rejected" ||
                row.optString("state") == "pending" &&
                    row.optString("orchestration_note") != "automation pending"
        }

        fun from(row: JSONObject?): OpenCodeQuestion? {
            val external = child(row, "external")
            val payload = child(external, "payload")
            if (IntentFlow.factoryHandoff(row))
                return OpenCodeQuestion(requireNotNull(row), payload, emptyList())
            if (field(external, "kind") != "form" || payload == null) return null
            val fields = records(payload.optJSONArray("fields"))
            val identified =
                field(child(payload, "metadata"), "kind") in setOf("question", "websearch.provider")
            if (fields.isEmpty() || !identified && field(payload, "title") != "Questions")
                return null
            for ((i, field) in fields.withIndex()) {
                if (
                    (field.optString("type") != "string" && !multiple(field)) ||
                        field.optBoolean("hidden") ||
                        records(field.optJSONArray("when")).isNotEmpty() ||
                        field.optString("key").isEmpty() ||
                        !identified && field.optString("key") != "q$i"
                )
                    return null
            }
            return OpenCodeQuestion(requireNotNull(row), payload, fields)
        }

        fun multiple(field: JSONObject): Boolean = field.optString("type") == "multiselect"

        fun questionText(schema: JSONObject): String {
            val title = field(schema, "title")
            val body = field(schema, "description")
            return if (TextPolicy.blank(title)) body
            else if (TextPolicy.blank(body) || title == body) title else "$title\n$body"
        }

        fun optionText(option: JSONObject): String {
            val label = option.optString("label", option.optString("value"))
            val detail = field(option, "description")
            return if (TextPolicy.blank(detail)) label else "$label\n$detail"
        }

        private fun optionLabel(schema: JSONObject, value: String): String =
            records(schema.optJSONArray("options"))
                .firstOrNull { it.optString("value") == value }
                ?.optString("label", value) ?: value

        fun archivedText(part: JSONObject): String = QuestionToolPresentation.archivedText(part)

        fun presentationPrompts(part: JSONObject): List<JSONObject> =
            QuestionToolPresentation.presentationPrompts(part)

        fun presentationAnswers(part: JSONObject, count: Int): List<List<String>>? =
            QuestionToolPresentation.presentationAnswers(part, count)
    }
}
