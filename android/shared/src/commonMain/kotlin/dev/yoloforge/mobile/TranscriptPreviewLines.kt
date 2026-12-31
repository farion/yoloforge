package dev.yoloforge.mobile

/** Visit blocks newest first. Keep styled subsequences and the original first-line marker. */
inline fun <T> ArrayDeque<T>.prependTranscriptLines(
    text: CharSequence,
    line: (text: CharSequence, first: Boolean) -> T,
) {
    var end = text.length
    while (end > 0 && size < 3) {
        var start = end
        while (start > 0 && text[start - 1] != '\n' && text[start - 1] != '\r') start--
        val content = text.subSequence(start, end)
        if (!TextPolicy.blank(content)) addFirst(line(content, start == 0))
        end = start - 1
    }
}
