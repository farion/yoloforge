package dev.yoloforge.mobile

/** Lossless display projection. Parsing never performs I/O or executes archive content. */
internal data class TranscriptDocument(val blocks: List<Block>) {
    sealed interface Block

    data class Prose(val lines: List<Inline>) : Block

    data class Code(val text: String, val language: String) : Block

    data class TableRow(val cells: List<Pair<List<Inline>, List<Inline>>>) : Block

    data class Inline(
        val text: String,
        val style: Style = Style.PLAIN,
        val target: String? = null,
        val strong: Boolean = false,
        val headingLevel: Int = 0,
    )

    enum class Style {
        PLAIN,
        BOLD,
        ITALIC,
        CODE,
    }
}

internal object TranscriptMarkdown {
    private val fence = Regex("^ {0,3}(`{3,}|~{3,})([^\\r\\n]*)$")
    private val heading = Regex("^ {0,3}#{1,6}[ \t]+(.+?)(?:[ \t]+#+)?[ \t]*$")
    private val bullet = Regex("^( {0,3})[-*+][ \t]+(?=\\S)")
    private val ordered = Regex("^ {0,3}[0-9]{1,9}[.)][ \t]+\\S")
    private val inline =
        Regex(
            "(\\\\[`*_\\[])|`([^`]+)`|(!?)\\[([^\\[\\]]+)\\]\\((?:<([^<>]+)>|([^\\s<>()]+))\\)" +
                "|\\*\\*([^*]+)\\*\\*|(?<!\\w)__([^_]+)__(?!\\w)" +
                "|(?<!\\*)\\*([^*\\s](?:[^*]*?[^*\\s])?)\\*(?!\\*)" +
                "|(?<!\\w)_([^_\\s](?:[^_]*?[^_\\s])?)_(?!\\w)"
        )
    private val newline = Regex("\\r\\n|\\n|\\r")

    fun parse(body: String): TranscriptDocument {
        val literals = TranscriptLiteralXml.ranges(body)
        if (literals.isNotEmpty()) {
            val result = ArrayList<TranscriptDocument.Block>()
            var start = 0
            for (range in literals) {
                result.addAll(parse(body.substring(start, range.first)).blocks)
                result.add(
                    TranscriptDocument.Prose(
                        listOf(TranscriptDocument.Inline(body.substring(range)))
                    )
                )
                start = range.last + 1
            }
            result.addAll(parse(body.substring(start)).blocks)
            return TranscriptDocument(result)
        }
        val blocks = ArrayList<TranscriptDocument.Block>()
        var opening: String? = null
        var language = ""
        val chunk = ArrayList<String>()
        for (line in body.split(newline)) {
            val match = fence.matchEntire(line)
            if (match != null && opening == null) {
                prose(chunk.joinToString("\n"), blocks)
                chunk.clear()
                opening = match.groupValues[1]
                language = TextPolicy.trim(match.groupValues[2]).split(Regex("\\s+"), limit = 2)[0]
            } else if (
                opening != null &&
                    match != null &&
                    match.groupValues[1].startsWith(opening) &&
                    TextPolicy.trim(match.groupValues[2]).isEmpty()
            ) {
                blocks.add(TranscriptDocument.Code(chunk.joinToString("\n"), language))
                chunk.clear()
                opening = null
            } else chunk.add(line)
        }
        if (opening == null) prose(chunk.joinToString("\n"), blocks)
        else blocks.add(TranscriptDocument.Code(chunk.joinToString("\n"), language))
        return TranscriptDocument(blocks.toList())
    }

    private fun prose(body: String, blocks: MutableList<TranscriptDocument.Block>) {
        val lines = body.split('\n')
        val paragraph = ArrayList<String>()
        fun flush() {
            val text = paragraph.joinToString("\n")
            if (TextPolicy.trim(text).isNotEmpty())
                blocks.add(TranscriptDocument.Prose(styled(text)))
            paragraph.clear()
        }
        var i = 0
        while (i < lines.size) {
            if (i + 1 < lines.size && tableHeader(lines[i], lines[i + 1])) {
                flush()
                val headings = cells(lines[i])
                i += 2
                var any = false
                while (i < lines.size) {
                    val values = cells(lines[i])
                    if (values.isEmpty()) break
                    any = true
                    blocks.add(
                        TranscriptDocument.TableRow(
                            (0 until maxOf(values.size, headings.size)).map { col ->
                                styled(headings.getOrElse(col) { "" }) to
                                    styled(values.getOrElse(col) { "" })
                            }
                        )
                    )
                    i++
                }
                if (!any) blocks.add(TranscriptDocument.Prose(styled(headings.joinToString(" | "))))
            } else paragraph.add(lines[i++])
        }
        flush()
    }

    fun styled(text: String): List<TranscriptDocument.Inline> = buildList {
        for ((index, line) in text.split('\n').withIndex()) {
            if (index > 0) add(TranscriptDocument.Inline("\n"))
            val title = heading.matchEntire(line)
            if (title != null) {
                val level = line.trimStart().takeWhile { it == '#' }.length
                addAll(
                    inline(title.groupValues[1]).map {
                        it.copy(strong = it.strong || level <= 4, headingLevel = level)
                    }
                )
            } else {
                val marker = bullet.find(line)
                if (marker != null) {
                    add(TranscriptDocument.Inline(marker.groupValues[1] + "• "))
                    addAll(inline(line.substring(marker.range.last + 1)))
                } else addAll(inline(line))
            }
        }
    }

    private fun inline(text: String): List<TranscriptDocument.Inline> = buildList {
        var start = 0
        for (match in inline.findAll(text)) {
            if (match.range.first > start)
                add(TranscriptDocument.Inline(text.substring(start, match.range.first)))
            val groups = match.groups
            when {
                groups[1] != null -> add(TranscriptDocument.Inline(groups[1]!!.value.substring(1)))
                groups[2] != null ->
                    add(TranscriptDocument.Inline(groups[2]!!.value, TranscriptDocument.Style.CODE))
                groups[3] != null -> {
                    val target = (groups[5] ?: groups[6])!!.value
                    if (
                        groups[3]!!.value.isEmpty() &&
                            (webTarget(target) || localFileTarget(target))
                    ) {
                        addAll(inline(groups[4]!!.value).map { it.copy(target = target) })
                    } else add(TranscriptDocument.Inline(match.value))
                }
                groups[7] != null || groups[8] != null ->
                    addAll(
                        inline((groups[7] ?: groups[8])!!.value).map {
                            if (it.style == TranscriptDocument.Style.PLAIN)
                                it.copy(style = TranscriptDocument.Style.BOLD)
                            else it.copy(strong = true)
                        }
                    )
                else ->
                    add(
                        TranscriptDocument.Inline(
                            (groups[9] ?: groups[10])!!.value,
                            TranscriptDocument.Style.ITALIC,
                        )
                    )
            }
            start = match.range.last + 1
        }
        if (start < text.length) add(TranscriptDocument.Inline(text.substring(start)))
    }

    fun isPromptMarkdown(text: String): Boolean {
        if (text.length > 64 * 1024 || text.toByteArray(Charsets.UTF_8).size > 64 * 1024)
            return false
        val lines = text.split(newline)
        return lines.withIndex().any { (index, line) ->
            fence.matches(line) ||
                heading.matches(line) ||
                bullet.containsMatchIn(line) ||
                ordered.containsMatchIn(line) ||
                index + 1 < lines.size && tableHeader(line, lines[index + 1]) ||
                inline.findAll(line).any { it.groups[1] == null }
        }
    }

    fun localFileTarget(target: String): Boolean {
        if (
            target.isEmpty() ||
                target.length > 4096 ||
                target.codePoints().anyMatch(Character::isISOControl) ||
                target.startsWith("#") ||
                target.startsWith("?") ||
                target.startsWith("//") ||
                target.startsWith("\\\\")
        )
            return false
        if (target.startsWith("file:", ignoreCase = true)) return true
        val first = target.split(Regex("[/\\\\#?]"), limit = 2)[0]
        return ':' !in first || target.matches(Regex("[A-Za-z]:[/\\\\].*"))
    }

    fun webTarget(target: String): Boolean =
        target.startsWith("https://") || target.startsWith("http://")

    /** Compatibility export for existing callers; the renderer no longer consumes HTML. */
    fun html(prose: String): String =
        prose.split('\n').joinToString("<br>") { line ->
            val title = heading.matchEntire(line)
            if (title != null) "<b>${inlineHtml(title.groupValues[1])}</b>"
            else {
                val marker = bullet.find(line)
                if (marker == null) inlineHtml(line)
                else
                    escape(marker.groupValues[1]) +
                        "• " +
                        inlineHtml(line.substring(marker.range.last + 1))
            }
        }

    private fun inlineHtml(text: String): String =
        inline(text).joinToString("") { run ->
            val value =
                when (run.style) {
                    TranscriptDocument.Style.PLAIN -> escape(run.text)
                    TranscriptDocument.Style.BOLD -> "<b>${escape(run.text)}</b>"
                    TranscriptDocument.Style.ITALIC -> "<i>${escape(run.text)}</i>"
                    TranscriptDocument.Style.CODE -> "<tt>${escape(run.text)}</tt>"
                }
            val emphasized = if (run.strong) "<b>$value</b>" else value
            if (run.target == null) emphasized
            else "<a href=\"${escape(run.target)}\">$emphasized</a>"
        }

    private fun escape(text: String): String =
        text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")

    private fun tableHeader(heading: String, separator: String): Boolean {
        val headings = cells(heading)
        val delimiters = cells(separator)
        return headings.size >= 2 &&
            headings.size == delimiters.size &&
            delimiters.all { it.matches(Regex(":?-{3,}:?")) }
    }

    private fun cells(line: String): List<String> {
        val result = ArrayList<String>()
        val text = TextPolicy.trim(line)
        val cell = StringBuilder()
        var escaped = false
        var code = false
        var delimiter = false
        for ((index, ch) in text.withIndex()) {
            if (ch == '\\' && !escaped && index + 1 < text.length && text[index + 1] == '|') {
                escaped = true
                continue
            }
            if (ch == '`' && !escaped) code = !code
            if (ch == '|' && !code && !escaped) {
                if (index > 0) result.add(TextPolicy.trim(cell.toString()))
                cell.clear()
                delimiter = true
            } else cell.append(ch)
            escaped = false
        }
        if (!delimiter) return emptyList()
        if (cell.isNotEmpty() || !text.endsWith("|")) result.add(TextPolicy.trim(cell.toString()))
        return result
    }
}
