package dev.yoloforge.mobile

/** UTF-16/line budget from the original client; a full-output action always remains available. */
class ToolPreview(private val limited: Boolean) {
    private var lines = 20
    private var units = 4096
    var cut = false
        private set

    fun take(text: String): String {
        if (text.isEmpty() || cut) return ""
        if (!limited) return text
        var max = minOf(units, text.length)
        if (
            max > 0 &&
                max < text.length &&
                text[max - 1].isHighSurrogate() &&
                text[max].isLowSurrogate()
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
