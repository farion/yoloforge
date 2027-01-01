package dev.yoloforge.mobile

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle

data class WorkMilestone(
    val icon: Icon,
    val description: String,
    val color: Int,
    val working: Boolean,
) {
    enum class Icon {
        QUEUED,
        IMPLEMENTED,
        REVIEWED,
        INTEGRATED,
        ACCEPTED,
    }
}

data class WorkCard(
    val title: String,
    val reference: String,
    val status: String,
    val color: Int,
    val description: String = status,
    val preview: String = "",
    val metadata: String = "",
    val footer: String = "",
    val error: String? = null,
    val compact: Boolean = false,
    val milestones: List<WorkMilestone> = emptyList(),
    val activityRole: String = "",
    val canAccept: Boolean = false,
    val acceptBlocked: String? = null,
    val tokens: String = "",
    val acceptanceStats: AcceptanceStats? = null,
    val intentState: IntentState? = null,
    val stateSince: Long = 0,
    val wrapFooter: Boolean = false,
    val runner: RunnerPresentation = RunnerPresentation(),
    val explanation: String = "",
) {
    private val runnerInFooter
        get() = wrapFooter || compact && metadata.isEmpty()

    internal fun metadataText() = if (runnerInFooter) metadata else runner.details(metadata, status)

    internal fun footerText() = if (runnerInFooter) runner.details(footer) else footer

    internal fun statusLabel() =
        runner.label(if (reference.isEmpty()) status else "$reference: $status")
}

data class WorkPreviewLine(val text: AnnotatedString, val color: Int, val active: Boolean)

data class AcceptanceStats(val added: String, val removed: String, val tokens: String) {
    internal fun annotatedText() = buildAnnotatedString {
        if (added.isNotEmpty()) {
            withStyle(SpanStyle(color = Color(FactoryColors.GREEN))) { append(added) }
            append("  ")
            withStyle(SpanStyle(color = Color(FactoryColors.RED))) { append(removed) }
            if (tokens.isNotEmpty()) append("  ")
        }
        append(tokens)
    }
}
