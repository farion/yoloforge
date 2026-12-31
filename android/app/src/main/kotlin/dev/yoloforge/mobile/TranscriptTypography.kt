package dev.yoloforge.mobile

/** Desktop conversation::cli_style / CommonMark typography, not status colors. */
internal object TranscriptTypography {
    const val EMPHASIS: Int = 0xfff5ad46.toInt()
    const val CODE_BACKGROUND: Int = 0xff16191f.toInt()

    fun strong(run: TranscriptDocument.Inline): Boolean =
        run.strong || run.style == TranscriptDocument.Style.BOLD

    fun color(run: TranscriptDocument.Inline): Int =
        when {
            run.target != null -> FactoryStyle.BLUE
            strong(run) -> EMPHASIS
            else -> FactoryStyle.TEXT
        }

    // CommonMark interpolates between the desktop's 16 pt heading and 14 pt body.
    fun size(run: TranscriptDocument.Inline): Float =
        when (run.headingLevel) {
            1 -> 16f
            2 -> 14f + 2f * .835f
            3 -> 14f + 2f * .668f
            4 -> 14f + 2f * .501f
            5 -> 14f + 2f * .334f
            6 -> 14f + 2f * .167f
            else -> 14f
        }
}
