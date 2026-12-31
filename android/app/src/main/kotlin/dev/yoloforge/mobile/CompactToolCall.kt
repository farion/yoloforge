package dev.yoloforge.mobile

import org.json.JSONObject

/** Call-list data only: never lay out output, errors, or patch bodies here. */
internal data class CompactToolCall(val name: String, val input: String, val status: String) {
    val text: String
        get() = "$name $input".trimEnd()

    companion object {
        fun instructionActivity(message: JSONObject, key: String): OpenCodeTranscript.Activity? {
            val role = message.optString("type", message.optString("role"))
            val text = message.optString("text")
            if (
                role != "system" &&
                    role != "skill" &&
                    !(role == "synthetic" &&
                        (text.startsWith("Instructions from: ") ||
                            message.optJSONObject("metadata")?.optJSONObject("instruction") !=
                                null))
            )
                return null
            return OpenCodeTranscript.Activity(
                "instruction",
                message,
                "",
                text,
                key,
                OpenCodeTranscript.ToolKey(key, -1, ""),
            )
        }

        fun instructionTitle(part: JSONObject): String =
            (part.opt("name") as? String)
                ?: (part.opt("description") as? String)
                ?: part.optString("text").lineSequence().firstOrNull { it.isNotBlank() }
                ?: "Anweisung"

        fun from(activity: OpenCodeTranscript.Activity, unnamed: String): CompactToolCall =
            if (activity.kind == "instruction")
                CompactToolCall(
                    instructionTitle(activity.value).split(Regex("\\s+")).joinToString(" ").trim(),
                    "",
                    "completed",
                )
            else if (activity.output != null)
                CompactToolCall(
                    "shell",
                    activity.command.split(Regex("\\s+")).joinToString(" ").trim(),
                    activity.status(),
                )
            else from(activity.value, unnamed).copy(status = activity.status())

        fun from(part: JSONObject, unnamed: String): CompactToolCall {
            val name = TranscriptToolHeading.name(part)
            val state = part.optJSONObject("state")
            val raw =
                state?.opt("input")?.takeUnless { it === JSONObject.NULL } ?: part.opt("input")
            val keys =
                if (TranscriptToolHeading.shell(name)) listOf("command")
                else
                    listOf(
                        "command",
                        "filePath",
                        "file_path",
                        "path",
                        "pattern",
                        "query",
                        "description",
                    )
            val patchPaths =
                if (name == "patch" || name == "apply_patch") PatchToolPaths.summary(part, raw)
                else null
            val input =
                patchPaths
                    ?: keys.firstNotNullOfOrNull { key ->
                        ((raw as? JSONObject)?.opt(key) as? String)?.takeIf { it.isNotBlank() }
                    }
                    ?: (raw as? String)?.takeUnless { TranscriptToolHeading.shell(name) }.orEmpty()
            return CompactToolCall(
                TranscriptToolHeading.displayName(name).ifEmpty { unnamed },
                input.split(Regex("\\s+")).joinToString(" ").trim(),
                ProjectAutomation.toolStatus(part),
            )
        }
    }
}
