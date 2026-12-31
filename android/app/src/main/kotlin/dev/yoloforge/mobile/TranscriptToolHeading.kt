package dev.yoloforge.mobile

import org.json.JSONObject

internal object TranscriptToolHeading {
    // Only strip the generated Factory server namespace, never arbitrary tool prefixes.
    private val managedTool =
        Regex(
            "^(?:yfr-([a-z0-9]+(?:-[a-z0-9]+)*)-([0-9]+)|yf-([a-z0-9]+(?:-[a-z0-9]+)*)-([0-9a-f]{12}))_(.+)$"
        )

    fun displayName(name: String): String {
        val match = managedTool.matchEntire(name) ?: return name
        val id = match.groups[1]?.value ?: match.groups[3]?.value ?: return name
        return if (id.length <= 64) match.groupValues[5] else name
    }

    fun name(part: JSONObject): String {
        var name = TranscriptNativeProjection.string(part, "name")
        if (TextPolicy.trim(name).isEmpty()) name = TranscriptNativeProjection.string(part, "tool")
        return if (TextPolicy.trim(name).isEmpty()) "" else name
    }

    fun shell(name: String): Boolean = name == "shell" || name == "bash"

    fun project(
        part: JSONObject,
        rawInput: Any?,
        label: (Int) -> String,
    ): OpenCodeTranscript.ToolHeading {
        val name = name(part)
        val shell = shell(name)
        val input = rawInput as? JSONObject
        var argument = ""
        var argumentKey = ""
        if (input != null && name.isNotEmpty()) {
            val keys =
                if (shell) listOf("command")
                else listOf("command", "filePath", "path", "pattern", "description", "query")
            for (key in keys) {
                val value = TranscriptNativeProjection.string(input, key)
                if (TextPolicy.trim(value).isNotEmpty()) {
                    argument = value
                    argumentKey = key
                    break
                }
            }
        }
        val showRawInput = shell || name.isEmpty()
        if (!showRawInput && rawInput is String && TextPolicy.trim(rawInput).isNotEmpty())
            argument = rawInput
        val status = ProjectAutomation.toolStatus(part)
        val state =
            when (status) {
                "pending" -> label(R.string.open_code_tool_pending)
                "streaming" ->
                    label(
                        if (shell) R.string.open_code_tool_writing_command
                        else R.string.open_code_tool_writing_input
                    )
                "running" ->
                    label(
                        if (shell && argument.isEmpty()) R.string.open_code_tool_missing_command
                        else R.string.open_code_tool_running
                    )
                "error",
                "failed" -> label(R.string.open_code_tool_error)
                "completed",
                "success" ->
                    if (name.isEmpty() || shell && argument.isEmpty())
                        label(R.string.open_code_tool_completed)
                    else ""
                "" -> label(R.string.open_code_tool_missing_status)
                else -> status
            }
        var title =
            "$ " +
                if (shell) "Shell"
                else if (name.isEmpty()) label(R.string.open_code_tool_unnamed) else name
        if (argument.isNotEmpty()) title += (if (shell) " · " else " ") + argument
        if (state.isNotEmpty()) title += " · $state"
        return OpenCodeTranscript.ToolHeading(name, title, argumentKey, showRawInput)
    }
}
