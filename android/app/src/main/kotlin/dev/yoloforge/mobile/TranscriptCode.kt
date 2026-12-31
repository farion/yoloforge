package dev.yoloforge.mobile

import java.util.Locale

internal data class TranscriptCodeLine(
    val text: String,
    val tone: Tone = Tone.BASE,
    val tokens: List<Token> = emptyList(),
) {
    enum class Tone {
        BASE,
        ADDED,
        REMOVED,
        MUTED,
        STRING,
        NUMBER,
        KEYWORD,
    }

    data class Token(val start: Int, val end: Int, val tone: Tone)
}

/** Diff numbering and syntax ranges are computed once, outside composition. */
internal object TranscriptCode {
    private val codeToken =
        Regex(
            "\"(?:\\\\.|[^\"\\\\])*\"|'(?:\\\\.|[^'\\\\])*'|//[^\\n]*|" +
                "\\b(?:fn|let|mut|pub|struct|impl|class|new|return|const|function|if|else|import|def|true|false|null|self|this)\\b" +
                "|\\b\\d+(?:\\.\\d+)?\\b"
        )
    private val scriptToken =
        Regex(
            "\"(?:\\\\.|[^\"\\\\])*\"|'(?:\\\\.|[^'\\\\])*'|#[^\\n]*|" +
                "\\b(?:and|as|assert|case|class|def|do|done|elif|else|except|export|fi|for|from|if|import|in|lambda|local|not" +
                "|None|False|True|return|then|try|while|with|yield)\\b|\\b\\d+(?:\\.\\d+)?\\b"
        )
    private val jsonToken =
        Regex("\"(?:\\\\.|[^\"\\\\])*\"|true|false|null|-?\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?")
    private val hunk = Regex("^@@ -(\\d+)(?:,\\d+)? \\+(\\d+)(?:,\\d+)? @@.*$")

    fun project(body: String, language: String, highlight: Boolean): List<TranscriptCodeLine> {
        val patch =
            language in setOf("diff", "patch") ||
                listOf("diff --git", "@@", "*** Begin Patch", "Index: ", "--- ")
                    .any(body::startsWith)
        if (!patch)
            return listOf(
                TranscriptCodeLine(
                    body,
                    tokens = if (highlight) tokens(body, 0, language) else emptyList(),
                )
            )
        var fileLanguage = ""
        var removed = 0L
        var added = 0L
        return body.split('\n').mapIndexed { index, value ->
            hunk.matchEntire(value)?.let {
                removed = it.groupValues[1].toIntOrNull()?.toLong() ?: 0
                added = it.groupValues[2].toIntOrNull()?.toLong() ?: 0
            }
            val header =
                listOf("+++ ", "--- ", "*** Add File: ", "*** Update File: ").any(value::startsWith)
            if (header) {
                fileLanguage =
                    TextPolicy.trim(value.split('\t', limit = 2)[0]).replace(Regex("^.*\\."), "")
                removed = 0
                added = 0
            }
            val tone =
                when {
                    !header && value.startsWith("+") -> TranscriptCodeLine.Tone.ADDED
                    !header && value.startsWith("-") -> TranscriptCodeLine.Tone.REMOVED
                    else -> TranscriptCodeLine.Tone.BASE
                }
            val number =
                when {
                    tone == TranscriptCodeLine.Tone.REMOVED && removed > 0 -> removed++
                    tone == TranscriptCodeLine.Tone.ADDED && added > 0 -> added++
                    value.startsWith(" ") && added > 0 ->
                        added++.also { if (removed > 0) removed++ }
                    else -> index + 1L
                }
            val text = String.format(Locale.ROOT, "%3d  %s", number, value)
            TranscriptCodeLine(text, tone, tokens(text, text.length - value.length, fileLanguage))
        }
    }

    private fun tokens(
        text: String,
        offset: Int,
        language: String,
    ): List<TranscriptCodeLine.Token> {
        val lang = language.lowercase(Locale.ROOT)
        if (lang in setOf("text", "txt", "plain", "plaintext")) return emptyList()
        val script =
            lang in setOf("py", "python", "sh", "bash", "shell", "zsh") ||
                lang.isEmpty() &&
                    Regex("(?s).*\\b(?:def |elif |import |from )[^\\n]+.*").matches(text)
        val pattern = if (lang == "json") jsonToken else if (script) scriptToken else codeToken
        return pattern
            .findAll(text, offset)
            .map { match ->
                val first = match.value[0]
                var tone =
                    when {
                        first == '/' || first == '#' -> TranscriptCodeLine.Tone.MUTED
                        first == '"' || first == '\'' -> TranscriptCodeLine.Tone.STRING
                        Character.isDigit(first) || first == '-' -> TranscriptCodeLine.Tone.NUMBER
                        else -> TranscriptCodeLine.Tone.KEYWORD
                    }
                if (lang == "json" && first == '"') {
                    var next = match.range.last + 1
                    while (next < text.length && Character.isWhitespace(text[next])) next++
                    if (next < text.length && text[next] == ':')
                        tone = TranscriptCodeLine.Tone.KEYWORD
                }
                TranscriptCodeLine.Token(match.range.first, match.range.last + 1, tone)
            }
            .toList()
    }
}
