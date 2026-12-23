package dev.yoloforge.mobile

/** Only the initial key-down submits; key-up never causes another delivery. */
internal object PromptDelivery {
    @JvmStatic
    fun effective(delivery: String, implementation: Boolean): String =
        if (implementation && delivery == "queue") "steer" else delivery

    @JvmStatic
    fun isTerminal(actual: String): Boolean = actual == "delivered" || actual == "cancelled"

    @JvmStatic
    fun shortcut(
        ctrl: Boolean,
        alt: Boolean,
        shift: Boolean,
        meta: Boolean,
        down: Boolean,
        repeat: Int,
    ): String? {
        if (!down || repeat != 0 || shift || meta) return null
        if (ctrl) return if (alt) "interrupt" else "steer"
        return if (alt) null else "queue"
    }

    @JvmStatic
    fun actions(actual: String): List<String> = when (actual) {
        "queue", "preparing" -> listOf("steer", "interrupt", "cancel")
        "steer", "interrupting" -> listOf("queue", "interrupt", "cancel")
        else -> emptyList()
    }

    @JvmStatic
    fun canChange(actual: String, pending: Boolean, operation: String, prompt: String): Boolean =
        (!pending && actual in listOf("queue", "steer")) ||
            (actual == "preparing" && operation == prompt)

    @JvmStatic
    fun target(path: String?, delivery: String?): String? {
        if (path == null) return null
        if (path.startsWith("/v1/tasks/") && path.endsWith("/inputs")) return path
        if (delivery == "queue" || path.endsWith("/queued-prompt")) return path
        if (path.startsWith("/v1/directs/") && path.endsWith("/prompt")) {
            return path.removeSuffix("/prompt") + "/idle/prompt"
        }
        if (path.startsWith("/v1/commands/") && path.endsWith("/manual-prompt")) {
            return path.removeSuffix("/manual-prompt") + "/idle/manual-prompt"
        }
        return null
    }
}
