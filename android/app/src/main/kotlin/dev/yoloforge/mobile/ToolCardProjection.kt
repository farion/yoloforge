package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

internal data class ToolCardLine(
    val text: String,
    val color: Int = FactoryStyle.MUTED,
    val bold: Boolean = false,
    val indent: Int = 0,
    val active: Boolean = false,
    val code: List<TranscriptCodeLine>? = null,
    val fileRead: Boolean = false,
    val key: String = "",
)

internal data class ToolCardState(val lines: List<ToolCardLine>, val cut: Boolean)

/** Pure projection of captured data; neither rendering nor expansion reads any status endpoint. */
internal object ToolCardProjection {
    fun from(
        activity: OpenCodeTranscript.Activity,
        limited: Boolean,
        label: (Int) -> String,
    ): ToolCardState {
        val lines = ArrayList<ToolCardLine>()
        val budget = ToolPreview(limited)
        val part = activity.value
        val state = part.optJSONObject("state")
        fun add(text: String, color: Int = FactoryStyle.MUTED) {
            val visible = budget.take(text)
            if (visible.isNotEmpty()) lines.add(ToolCardLine(visible, color))
        }
        fun code(
            text: String,
            language: String = "",
            highlight: Boolean = false,
            fileRead: Boolean = false,
            key: String = "",
        ) {
            val visible = budget.take(text)
            if (visible.isNotEmpty())
                lines.add(
                    ToolCardLine(
                        visible,
                        code = TranscriptCode.project(visible, language, highlight),
                        fileRead = fileRead,
                        key = key,
                    )
                )
        }
        val capturedOutput = activity.output
        if (capturedOutput != null) {
            val title =
                if (activity.kind == "command") "$ " + activity.command
                else CompactToolCall.instructionTitle(part)
            lines.add(ToolCardLine(budget.take(title), active = true))
            if (part.optJSONObject("output")?.optBoolean("truncated") == true)
                lines.add(ToolCardLine("Die erfasste Toolausgabe ist gekürzt.", FactoryStyle.AMBER))
            add(capturedOutput)
            return ToolCardState(lines.toList(), budget.cut)
        }
        val prompts = OpenCodeQuestion.presentationPrompts(part)
        if (prompts.isNotEmpty()) return questions(part, prompts, label)

        val rawInput = field(state, part, "input")
        val subagent = TranscriptToolHeading.name(part) == "subagent"
        val inputValue =
            if (subagent && rawInput is String) {
                ToolJson.pretty(rawInput)?.let { json ->
                    if (json.startsWith("{")) JSONObject(json) else rawInput
                } ?: rawInput
            } else rawInput
        val input = inputValue as? JSONObject
        val heading = TranscriptToolHeading.project(part, inputValue, { label(it) })
        val metadata = state?.optJSONObject("metadata")
        val genericJson =
            heading.name !in listOf("shell", "bash", "read", "read_file") &&
                text(input, "patchText").isEmpty() &&
                text(metadata, "diff").isEmpty() &&
                (metadata?.optJSONArray("files")?.length() ?: 0) == 0
        lines.add(ToolCardLine(budget.take(heading.text), active = activity.background == null))
        if (subagent && input != null) {
            for (key in input.keys()) when (key) {
                "description",
                "sessionID" -> Unit
                "prompt" -> add(value(input.opt(key)))
                else -> add("$key: ${value(input.opt(key))}")
            }
        } else if (genericJson && !absent(inputValue)) {
            val raw = value(inputValue)
            val json = ToolJson.pretty(raw)
            code(json ?: raw, "json", json != null)
        } else if (input != null) {
            for (key in input.keys()) {
                if (budget.cut) break
                if (key == heading.argumentKey) continue
                val value = input.opt(key)
                if (key == "patchText" && value is String) code(value, "patch", true)
                else add("$key: ${value(value)}")
            }
        } else if (heading.showRawInput || inputValue !is String) add(value(inputValue))
        if (metadata != null) {
            var patchShown = input != null && text(input, "patchText").isNotEmpty()
            val files = metadata.optJSONArray("files")
            if (!patchShown && files != null)
                for (i in 0 until files.length()) {
                    if (budget.cut) break
                    val file = files.optJSONObject(i)
                    add(text(file, "file"))
                    val patch = text(file, "patch")
                    if (patch.isNotEmpty()) {
                        code(patch, "patch", true)
                        patchShown = true
                    }
                }
            if (!patchShown) code(text(metadata, "diff"), "patch", true)
            if (metadata.optBoolean("truncated"))
                lines.add(
                    ToolCardLine(label(R.string.open_code_tool_truncated), FactoryStyle.AMBER)
                )
        }
        val output = outputValue(state, part)
        val error = value(field(state, part, "error"))
        if (!budget.cut) {
            val rendered =
                if (subagent)
                    TranscriptSubagentResult.startOutput(output(output))
                        .takeUnless {
                            it == TranscriptSubagentResult.startSession(part, output(output))
                        }
                        .orEmpty()
                else output(output)
            if (fileRead(heading.name, rendered)) {
                lines.add(ToolCardLine(label(R.string.open_code_file_read), FactoryStyle.BLUE))
                code(rendered, fileRead = true, key = "output")
            } else if (genericJson) {
                for ((index, section) in ToolJson.outputSections(rendered).withIndex()) {
                    code(
                        section.text,
                        if (section.json) "json" else "",
                        section.json,
                        key = if (index == 0) "output" else "output-text-$index",
                    )
                }
            } else code(rendered, key = "output")
            if (error.isNotEmpty())
                lines.add(ToolCardLine(budget.take(error), FactoryStyle.RED, key = "error"))
            if (absent(inputValue) && absent(output) && error.isEmpty())
                code(value(part), "json", true)
        }
        activity.background?.let { background ->
            val status =
                when {
                    background.running() -> label(R.string.open_code_tool_running)
                    background.result == null -> ""
                    background.result?.status() == "failed" -> label(R.string.open_code_tool_error)
                    else -> label(R.string.open_code_tool_completed)
                }
            val title =
                "${label(R.string.open_code_background_task)} · ${background.id}" +
                    if (status.isEmpty()) "" else " · $status"
            lines.add(ToolCardLine(budget.take(title), active = true, key = "background"))
            background.result?.let { result ->
                code(result.output.orEmpty(), key = "background-output")
            }
        }
        return ToolCardState(lines.toList(), budget.cut)
    }

    private fun questions(
        part: JSONObject,
        prompts: List<JSONObject>,
        label: (Int) -> String,
    ): ToolCardState {
        val lines = ArrayList<ToolCardLine>()
        val answers = OpenCodeQuestion.presentationAnswers(part, prompts.size)
        val pairs = ArrayList<String>()
        for ((i, prompt) in prompts.withIndex()) {
            if (i > 0) lines.add(ToolCardLine(" "))
            val header = text(prompt, "header")
            val question = text(prompt, "question")
            lines.add(
                ToolCardLine(
                    header.ifEmpty { question },
                    FactoryStyle.AMBER,
                    bold = true,
                    active = i == 0,
                )
            )
            if (header.isNotEmpty()) lines.add(ToolCardLine(question, FactoryStyle.TEXT))
            lines.add(ToolCardLine(" "))
            lines.add(ToolCardLine(label(R.string.question_options), bold = true))
            val options = prompt.getJSONArray("options")
            for (j in 0 until options.length()) {
                val option = options.getJSONObject(j)
                val title = text(option, "label")
                val selected = answers?.get(i)?.contains(title) == true
                lines.add(
                    ToolCardLine(
                        (if (selected) "✓ " else "• ") + title,
                        if (selected) FactoryStyle.GREEN else FactoryStyle.TEXT,
                        bold = true,
                        indent = 18,
                    )
                )
                if (option.has("description"))
                    lines.add(ToolCardLine(text(option, "description"), indent = 40))
            }
            for (key in listOf("multiple", "custom")) if (prompt.has(key))
                lines.add(ToolCardLine("$key: ${prompt.opt(key)}", indent = 18))
            if (answers != null) {
                val answer = answers[i]
                lines.add(ToolCardLine(" "))
                val agent =
                    (part.opt("factory_answer_agent") as? String)?.takeIf { it.isNotBlank() }
                val heading =
                    if (agent == null) label(R.string.question_answer)
                    else label(R.string.question_answer_by_agent).replace("%1\$s", agent)
                lines.add(
                    ToolCardLine(
                        heading,
                        if (answer.isEmpty()) FactoryStyle.MUTED else FactoryStyle.GREEN,
                        bold = true,
                    )
                )
                if (answer.isEmpty())
                    lines.add(ToolCardLine(label(R.string.question_no_answer), indent = 18))
                for (entry in answer) lines.add(
                    ToolCardLine(entry, FactoryStyle.TEXT, bold = true, indent = 18)
                )
                pairs.add(
                    "\"$question\"=\"${if (answer.isEmpty()) "Unanswered" else answer.joinToString(", ")}\""
                )
            }
        }
        val answeringAgent =
            (part.opt("factory_answer_agent") as? String)?.takeIf { it.isNotBlank() }
        val reason = (part.opt("factory_answer_reason") as? String)?.takeIf { it.isNotBlank() }
        if (answeringAgent != null && reason != null) {
            lines.add(ToolCardLine(label(R.string.question_answer_reason).replace("%1\$s", reason)))
        }
        val state = part.optJSONObject("state")
        val output = output(outputValue(state, part))
        val expected =
            "User has answered your questions: ${pairs.joinToString(", ")}. You can now continue with the user's answers in mind."
        if (output.isNotEmpty() && (answers == null || output != expected))
            lines.add(ToolCardLine(output, FactoryStyle.TEXT))
        if (state?.optJSONObject("metadata")?.optBoolean("truncated") == true)
            lines.add(ToolCardLine(label(R.string.open_code_tool_truncated), FactoryStyle.AMBER))
        val error = value(field(state, part, "error"))
        if (error.isNotEmpty()) lines.add(ToolCardLine(error, FactoryStyle.RED))
        return ToolCardState(lines.toList(), false)
    }

    private fun field(state: JSONObject?, part: JSONObject, key: String): Any? =
        if (state == null || state.isNull(key)) part.opt(key) else state.opt(key)

    private fun outputValue(state: JSONObject?, part: JSONObject): Any? {
        val content = state?.opt("content")
        return if (absent(content)) field(state, part, "output") else content
    }

    private fun absent(value: Any?): Boolean = value == null || value === JSONObject.NULL

    private fun value(value: Any?): String {
        if (absent(value)) return ""
        return try {
            when (value) {
                is JSONObject -> value.toString(2)
                is JSONArray -> value.toString(2)
                else -> value.toString()
            }
        } catch (_: org.json.JSONException) {
            value.toString()
        }
    }

    private fun output(value: Any?): String {
        if (value !is JSONArray) return value(value)
        if ((0 until value.length()).none { (value.opt(it) as? JSONObject)?.opt("text") is String })
            return value(value)
        return (0 until value.length()).joinToString("\n") { index ->
            val item = value.opt(index)
            (item as? JSONObject)?.opt("text") as? String ?: value(item)
        }
    }

    private fun text(objectValue: JSONObject?, key: String): String =
        objectValue?.opt(key) as? String ?: ""

    private fun fileRead(name: String, output: String): Boolean {
        if (name != "read" && name != "read_file") return false
        return Regex("Read file .+, (?:0 lines|lines [0-9]+-[0-9]+)")
            .matches(output.substringBefore('\n').removeSuffix("\r"))
    }
}
