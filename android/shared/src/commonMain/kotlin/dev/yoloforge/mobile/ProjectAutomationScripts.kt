package dev.yoloforge.mobile

/** Recognizes executed validation/release scripts, not mentions of their filenames. */
object ProjectAutomationScripts {
    private val segments = Regex("[;|&\n]")
    private val words = Regex("\\s+")
    private val toolTypes = setOf("tool", "tool-call", "tool_call", "tool-result", "tool_result")
    private val shell = setOf("bash", "sh", "/bin/bash", "/bin/sh")
    private val scripts =
        setOf(
            ".factory/validate.sh",
            "./.factory/validate.sh",
            ".factory/release.sh",
            "./.factory/release.sh",
        )

    fun isShellTool(type: String, name: String): Boolean =
        type in toolTypes && (name == "bash" || name == "shell")

    fun command(input: String, status: String, started: Boolean): String {
        if (status == "pending" && !started) return ""
        for (segment in input.splitToSequence(segments)) {
            val tokens = segment.trim().split(words)
            val first = tokens.first().trim('"', '\'')
            val executable =
                if (first in shell)
                    tokens.asSequence().drop(1).firstOrNull { !it.startsWith("-") }?.trim('"', '\'')
                else first
            if (executable in scripts) return input
        }
        return ""
    }

    fun running(status: String): Boolean = status == "running" || status == "streaming"

    fun caption(command: String): String {
        val first = command.lineSequence().first()
        return first.take(100) + if (command == first && first.length <= 100) "" else "…"
    }
}
