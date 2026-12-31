package dev.yoloforge.mobile

/** Java-era text validation is retained exactly across the Kotlin interoperability boundary. */
internal object TextPolicy {
    fun blank(value: String): Boolean = value.codePoints().allMatch { Character.isWhitespace(it) }

    fun strip(value: String): String = value.trim { Character.isWhitespace(it) }

    fun stripTrailing(value: String): String = value.trimEnd { Character.isWhitespace(it) }

    fun trim(value: String): String = value.trim { it <= ' ' }
}
