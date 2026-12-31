package dev.yoloforge.mobile

import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.sp

/** Desktop conversation::cli_style / CommonMark typography, not status colors. */
object TranscriptTypography {
    // Compose defaults to no font padding on Android. Measure and render with the same style.
    internal val body = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 14.sp)

    const val EMPHASIS: Int = 0xfff5ad46.toInt()
    const val CODE_BACKGROUND: Int = FactoryColors.PANEL

    fun strong(run: TranscriptDocument.Inline): Boolean =
        run.strong || run.style == TranscriptDocument.Style.BOLD

    fun color(run: TranscriptDocument.Inline): Int =
        when {
            run.target != null -> FactoryColors.BLUE
            strong(run) -> EMPHASIS
            else -> FactoryColors.TEXT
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
