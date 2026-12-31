package dev.yoloforge.mobile

/** Java-era text validation is retained exactly across the Kotlin interoperability boundary. */
object TextPolicy {
    // Schema limits count a UTF-16 surrogate pair as one character.
    internal fun codePoints(value: String): Int =
        value.length -
            (1 until value.length).count {
                value[it].isLowSurrogate() && value[it - 1].isHighSurrogate()
            }

    // Java whitespace excludes non-breaking spaces, unlike Kotlin Char.isWhitespace().
    internal fun whitespace(c: Char): Boolean =
        c.isWhitespace() && c != '\u00a0' && c != '\u2007' && c != '\u202f'

    fun blank(value: CharSequence): Boolean = value.all(::whitespace)

    fun strip(value: String): String = value.trim(::whitespace)

    fun stripTrailing(value: String): String = value.trimEnd(::whitespace)

    fun trim(value: String): String = value.trim { it <= ' ' }
}
