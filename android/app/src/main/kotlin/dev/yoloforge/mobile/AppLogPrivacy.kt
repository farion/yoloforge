package dev.yoloforge.mobile

/** Redact before both in-memory publication and persistence, not just during export. */
internal object AppLogPrivacy {
    private val headers =
        Regex("""(?im)\b(authorization|proxy-authorization|cookie|set-cookie)\s*:\s*[^\r\n]*""")
    private val authorization = Regex("""(?i)\b(Bearer|Basic)\s+[A-Za-z0-9._~+/=-]+""")
    private val credentials =
        Regex(
            """(?i)(["']?(?:(?:access|refresh)[_-]?token|token|password|passwd|(?:client[_-]?)?secret|api[_-]?key|authorization|cookie|set-cookie)["']?\s*[:=]\s*)(?:"(?:\\[^\r\n]|[^"\\\r\n])*"|'(?:\\[^\r\n]|[^'\\\r\n])*'|[^\s&,;]+)"""
        )
    private val userInfo = Regex("""(https?://)[^/\s@]+@""", RegexOption.IGNORE_CASE)

    fun clean(message: String, secrets: List<String> = emptyList()): String {
        var text = message
        for (secret in secrets.filter { it.isNotEmpty() }.sortedByDescending { it.length }) {
            text = text.replace(secret, "[redacted]")
        }
        text = userInfo.replace(text) { "${it.groupValues[1]}[redacted]@" }
        text = headers.replace(text) { "${it.groupValues[1]}: [redacted]" }
        text = authorization.replace(text) { "${it.groupValues[1]} [redacted]" }
        return credentials.replace(text) { "${it.groupValues[1]}[redacted]" }.take(4096)
    }
}
