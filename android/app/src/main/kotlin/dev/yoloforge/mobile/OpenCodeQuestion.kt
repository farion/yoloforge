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
    private val raw: Boolean = false,
) {
    fun id(): String = row.optString("id")

    fun command(): String = row.optString("command_id")

    fun beforeSource(): Boolean = field(child(payload, "metadata"), "kind") == "websearch.provider"

    fun version(): String = "${id()}:${row.optLong("revision")}"

    fun plaintext(): String? = if (raw) row.toString(2) else null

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
        !raw &&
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
        val sourceFields =
            if (raw) payload?.optJSONArray("fields") ?: payload?.optJSONArray("questions") else null
        if (prompts.isEmpty() || prompts.size != (sourceFields?.length() ?: fields.size))
            return false
        return prompts.indices.all {
            val schema = if (sourceFields != null) sourceFields.optJSONObject(it) else fields[it]
            val body = field(schema, "description").ifEmpty { field(schema, "question") }
            !TextPolicy.blank(body) && body == field(prompts[it], "question")
        }
    }

    data class Placement(val index: Int, val before: Boolean)

    fun placement(rows: List<ConversationHistory.Message>): Placement =
        QuestionPlacement.resolve(this, rows)

    class Reply(val question: OpenCodeQuestion, draft: JSONObject?) :
        QuestionReply<Choice>(choices(question, draft)) {
        val images = ArrayList<JSONObject>()

        init {
            if (child(draft, "fields") != null && draft?.optInt("version") == 1)
                images.addAll(records(draft.optJSONArray("images")))
        }

        override fun version() = question.version()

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

    class Choice(val schema: JSONObject, value: Any?, draft: JSONObject?) :
        QuestionChoice(
            title = schema.optString("title", schema.optString("key")),
            heading = questionText(schema),
            options =
                records(schema.optJSONArray("options")).map {
                    val key = it.optString("value")
                    Option(key, it.optString("label", key), optionText(it))
                },
            multiple = OpenCodeQuestion.multiple(schema),
            custom = schema.optBoolean("custom"),
            required = schema.optBoolean("required"),
        ) {
        override val minimum
            get() = schema.optLong(if (multiple) "minItems" else "minLength", 0)

        override val maximum
            get() = schema.optLong(if (multiple) "maxItems" else "maxLength", Long.MAX_VALUE)

        init {
            when {
                draft != null -> {
                    val values = draft.optJSONArray("selected")
                    if (values != null)
                        for (i in 0 until values.length()) selected.add(values.optString(i))
                    own = draft.optBoolean("own")
                    text = draft.optString("text")
                }
                value is String -> restore(value)
                value is JSONArray -> restore(List(value.length()) { value.optString(it) })
            }
        }

        fun key(): String = schema.optString("key")

        fun value(): Any = if (multiple) JSONArray(values()) else singleValue()
    }

    companion object {
        private val nativeFieldKeys =
            setOf(
                "key",
                "type",
                "title",
                "description",
                "options",
                "required",
                "hidden",
                "when",
                "custom",
                "default",
                "minLength",
                "maxLength",
                "minItems",
                "maxItems",
            )
        private val nativeOptionKeys = setOf("value", "label", "description")

        private fun choices(question: OpenCodeQuestion, draft: JSONObject?): List<Choice> {
            val stored = child(draft, "fields")?.takeIf { draft?.optInt("version") == 1 } ?: draft
            val saved = question.row.optJSONObject("answer")
            return question.fields.map { field ->
                val key = field.optString("key")
                val value =
                    if (saved != null && saved.has(key)) saved.opt(key) else field.opt("default")
                Choice(field, value, child(stored, key))
            }
        }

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

        /** History keeps the complete receipt even when neither answer editor supports it. */
        fun forHistory(row: JSONObject): OpenCodeQuestion =
            from(row)
                ?: OpenCodeQuestion(
                    row,
                    child(child(row, "external"), "payload"),
                    emptyList(),
                    raw = true,
                )

        fun allowsInlineAnswer(row: JSONObject): Boolean {
            if (IntentFlow.factoryHandoff(row) || ConversationQuestions.metadata(row)) return false
            val external = child(row, "external")
            val payload = child(external, "payload") ?: return false
            return when (field(external, "kind")) {
                "permission" -> true
                "form" ->
                    !questionForm(payload) &&
                        !payload.has("questions") &&
                        formFields(payload)?.all {
                            FormFieldUi.supportsType(it.optString("type"))
                        } == true
                else -> false
            }
        }

        private fun identifiedQuestion(payload: JSONObject): Boolean =
            field(child(payload, "metadata"), "kind") in setOf("question", "websearch.provider")

        private fun questionForm(payload: JSONObject): Boolean =
            identifiedQuestion(payload) || field(payload, "title") == "Questions"

        private fun formFields(payload: JSONObject): List<JSONObject>? {
            val schemas = payload.optJSONArray("fields") ?: return null
            val fields = records(schemas)
            if (fields.isEmpty() || fields.size != schemas.length()) return null
            val keys = fields.map { it.opt("key") }
            if (keys.any { it !is String || it.isBlank() } || keys.toSet().size != fields.size)
                return null
            return fields
        }

        private fun supportsNativeField(schema: JSONObject): Boolean {
            if (schema.keys().asSequence().any { it !in nativeFieldKeys }) return false
            if (schema.opt("type") != "string" && schema.opt("type") != "multiselect") return false
            if (schema.optBoolean("hidden")) return false
            if (!schema.isNull("when") && schema.optJSONArray("when")?.length() != 0) return false
            if (schema.isNull("options")) return true
            val options = schema.optJSONArray("options") ?: return false
            return (0 until options.length()).all { i ->
                val option = options.optJSONObject(i)
                option != null &&
                    option.opt("value") is String &&
                    option.keys().asSequence().all { it in nativeOptionKeys }
            }
        }

        /** Native reply controls accept only their own supported receipt schemas. */
        fun from(row: JSONObject?): OpenCodeQuestion? {
            val external = child(row, "external")
            val payload = child(external, "payload")
            if (IntentFlow.factoryHandoff(row))
                return OpenCodeQuestion(requireNotNull(row), payload, emptyList())
            if (field(external, "kind") != "form" || payload == null) return null
            if (
                ConversationQuestions.metadata(requireNotNull(row)) ||
                    payload.has("questions") ||
                    !questionForm(payload)
            )
                return null
            val fields = formFields(payload) ?: return null
            val identified = identifiedQuestion(payload)
            for ((i, field) in fields.withIndex()) {
                if (!supportsNativeField(field) || !identified && field.optString("key") != "q$i")
                    return null
            }
            return OpenCodeQuestion(row, payload, fields)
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
