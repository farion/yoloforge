package dev.yoloforge.mobile

/** UTF-16/line budget from the original client; a full-output action always remains available. */
internal class ToolPreview(private val limited: Boolean) {
    private var lines = 20
    private var units = 4096
    var cut = false

    fun take(text: String): String {
        if (text.isEmpty() || cut) return ""
        if (!limited) return text
        var max = minOf(units, text.length)
        if (
            max > 0 &&
                max < text.length &&
                Character.isHighSurrogate(text[max - 1]) &&
                Character.isLowSurrogate(text[max])
        )
            max--
        var end = 0
        while (end < max && lines > 0) {
            while (end < max) if (text[end++] == '\n') break
            lines--
        }
        units -= end
        cut = end < text.length
        if (!cut && lines > 0) return text
        if (end > 0 && text[end - 1] == '\n') {
            end--
            if (end > 0 && text[end - 1] == '\r') end--
        }
        return text.substring(0, end)
    }
}
