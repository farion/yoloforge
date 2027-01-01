package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** Project the archived envelope, keeping the complete original on the prompt disclosure. */
internal data class TranscriptReworkPrompt(val followup: String, val context: List<Line>) {
    data class Line(val label: Int, val text: String, val depth: Int, val heading: Boolean)

    companion object {
        fun profile(spec: JSONObject?): String = buildString {
            for ((key, label) in
                listOf(
                    "toolchain" to "Toolchain",
                    "start_command" to "Start command",
                    "test_command" to "Test command",
                )) {
                val value = TranscriptNativeProjection.string(spec, key)
                if (value.isBlank()) continue
                if (isEmpty()) append("\n\nProject execution profile:")
                append("\n$label: $value")
            }
        }

        fun parse(text: String, profile: String = ""): TranscriptReworkPrompt? {
            if (!text.startsWith(BuildConfig.REWORK_CONTEXT_PREFIX)) return null
            val tail = text.removePrefix(BuildConfig.REWORK_CONTEXT_PREFIX)
            val separator = tail.indexOf(BuildConfig.REWORK_FOLLOWUP_SEPARATOR)
            if (separator < 0) return null
            val context = tail.substring(0, separator)
            val suffix =
                tail
                    .substring(separator + BuildConfig.REWORK_FOLLOWUP_SEPARATOR.length)
                    .trimEnd()
                    .removeSuffix(BuildConfig.REWORK_HANDOFF.trimEnd())
            val lines = buildList {
                try {
                    val array = JSONArray(context)
                    for (n in 0 until array.length()) {
                        if (n != 0) add(Line(0, "", 0, false))
                        value(array.opt(n), 0)
                    }
                } catch (_: JSONException) {
                    add(Line(0, context, 0, false))
                }
            }
            val end =
                listOf(BuildConfig.REWORK_WORKTREE, BuildConfig.REWORK_TARGET_WORKTREE).maxOf {
                    suffix.lastIndexOf(profile + it.trimEnd())
                }
            val followup = (if (end >= 0) suffix.substring(0, end) else suffix).trimEnd()
            return TranscriptReworkPrompt(followup, lines)
        }

        private val order =
            listOf("user", "followup_prompts", "answered_questions", "question", "answer")

        private fun MutableList<Line>.value(value: Any?, depth: Int) {
            when {
                value is JSONObject && value.length() > 0 -> {
                    val keys =
                        order.filter(value::has) +
                            value.keys().asSequence().filterNot(order::contains).sorted()
                    for (key in keys) {
                        val child = value.opt(key)
                        if (key == "user" && value.isNull(key)) continue
                        if (
                            key in listOf("followup_prompts", "answered_questions") &&
                                child is JSONArray &&
                                child.length() == 0
                        )
                            continue
                        val label =
                            when (key) {
                                "user" -> R.string.rework_context_user
                                "followup_prompts" -> R.string.rework_context_followups
                                "answered_questions" -> R.string.rework_context_questions
                                "intent_requirements" -> R.string.rework_context_requirements
                                "question",
                                "questions" -> R.string.rework_context_question
                                "answer" -> R.string.rework_context_answer
                                "accepted_unix_ms" -> R.string.rework_context_accepted
                                else -> 0
                            }
                        add(Line(label, key, depth, true))
                        value(child, depth + 1)
                    }
                }
                value is JSONArray && value.length() > 0 ->
                    for (n in 0 until value.length()) value(value.opt(n), depth)
                else -> add(Line(0, value.toString(), depth, false))
            }
        }
    }
}
