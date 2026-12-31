package dev.yoloforge.mobile

interface RunnerPresence {
    fun name(id: String): String?

    fun offline(id: String): Boolean?
}

data class RunnerPresentation(
    private val connections: RunnerPresence? = null,
    private val id: String = "",
    private val savedName: String? = null,
    private val snapshotOffline: Boolean = false,
) {
    private val name
        get() = savedName ?: connections?.name(id) ?: id

    fun offline() = connections?.offline(id) ?: snapshotOffline

    fun assignment(original: String) =
        if (offline()) "Runner: $name (offline)" else "Runner: $original"

    fun color(normal: Int) = if (offline()) FactoryColors.MUTED else normal

    fun label(text: String): String =
        if (offline() && text.endsWith(": $name")) "$text (offline)" else text

    fun details(text: String, status: String = ""): String {
        if (!offline() || status.endsWith(": $name")) return text
        val marked = "$name (offline)"
        return when {
            text == name -> marked
            text.endsWith(": $name") -> label(text)
            text.startsWith("$name · ") -> marked + text.removePrefix(name)
            text.endsWith(" · $name") -> "$text (offline)"
            text.contains("„$name“") -> text.replace("„$name“", "„$marked“")
            text.isBlank() -> marked
            else -> "$marked · $text"
        }
    }
}
