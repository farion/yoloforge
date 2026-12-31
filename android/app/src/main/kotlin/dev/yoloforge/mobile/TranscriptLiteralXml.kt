package dev.yoloforge.mobile

/** Source ranges only: no XML execution, entity decoding, or Markdown inside envelopes. */
internal object TranscriptLiteralXml {
    private val element = Regex("^<([A-Za-z][A-Za-z0-9_:-]*)(?=\\s|>)")

    fun ranges(text: String): List<IntRange> = buildList {
        var offset = 0
        var covered = 0
        var fence: Pair<Char, Int>? = null
        for (line in text.splitToSequence('\n')) {
            val start = offset
            offset += line.length + 1
            if (start < covered) continue
            val trimmed = line.trimStart()
            val marker = trimmed.firstOrNull()
            val count = trimmed.takeWhile { it == marker }.length
            if (marker in listOf('`', '~') && count >= 3) {
                val opening = fence
                if (opening == null) fence = requireNotNull(marker) to count
                else if (
                    opening.first == marker &&
                        count >= opening.second &&
                        trimmed.substring(count).isBlank()
                )
                    fence = null
                continue
            }
            if (fence != null) continue
            val name = element.find(trimmed)?.groupValues?.get(1) ?: continue
            val closing = "</$name>"
            val end =
                text.indexOf(closing, start).let {
                    if (it >= 0) it + closing.length
                    else if (
                        name in listOf("mcp_instructions", "background-result", "system-update")
                    )
                        text.length
                    else -1
                }
            if (end >= 0) {
                add(start until end)
                covered = end
            }
        }
    }
}
