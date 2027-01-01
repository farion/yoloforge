package dev.yoloforge.mobile

import android.animation.ValueAnimator
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import dev.yoloforge.mobile.OpenCodeTranscript.PreviewLine

/** Mounting/animation boundary for the existing board. */
internal class WorkCardView(context: Context) : AbstractComposeView(context) {
    private var card by mutableStateOf<WorkCard?>(null)
    private var lines by mutableStateOf<List<WorkPreviewLine>>(emptyList())
    private var open: () -> Unit = {}
    private var accept: () -> Unit = {}
    private var animationHolds = 0
    var inspect by mutableStateOf<(() -> Unit)?>(null)

    init {
        setViewCompositionStrategy(
            object : ViewCompositionStrategy {
                override fun installFor(view: AbstractComposeView): () -> Unit = {}
            }
        )
    }

    fun retainAnimation() {
        animationHolds++
    }

    fun releaseAnimation() {
        check(animationHolds > 0)
        animationHolds--
        if (animationHolds == 0 && !isAttachedToWindow) disposeComposition()
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        if (animationHolds == 0) disposeComposition()
    }

    fun show(value: WorkCard, open: () -> Unit, accept: () -> Unit = {}) {
        card = value
        this.open = open
        this.accept = accept
    }

    fun preview(value: List<PreviewLine>) {
        lines = value.map { WorkPreviewLine(previewAnnotatedText(it.text), it.color, it.active) }
    }

    fun textBlocks(): List<String> =
        card?.let {
            listOf(
                it.title,
                it.reference,
                it.status,
                it.description,
                it.preview,
                it.metadata,
                it.footer,
            ) + lines.map { line -> line.text.text }
        } ?: emptyList()

    @Composable
    override fun Content() {
        card?.let { value ->
            YoloTheme {
                WorkCardScreen(
                    value,
                    lines,
                    AndroidWorkCardResources,
                    workMotionEnabled(),
                    { open() },
                    { accept() },
                    inspect,
                    context.getString(R.string.overview_relations_select),
                )
            }
        }
    }
}

private object AndroidWorkCardResources : WorkCardResources {
    override val acceptLabel = IntentAction.Accept.label

    @Composable override fun acceptanceIcon(): Painter = painterResource(R.drawable.ic_check)

    @Composable
    override fun milestoneIcon(icon: WorkMilestone.Icon): Painter =
        painterResource(
            when (icon) {
                WorkMilestone.Icon.QUEUED -> R.drawable.ic_clock
                WorkMilestone.Icon.IMPLEMENTED -> R.drawable.ic_gear_six
                WorkMilestone.Icon.REVIEWED -> R.drawable.ic_shield_check
                WorkMilestone.Icon.INTEGRATED -> R.drawable.ic_plugs_connected
                WorkMilestone.Icon.ACCEPTED -> R.drawable.ic_check_circle
            }
        )

    @Composable
    override fun statusIcon(status: String, color: Int) =
        statusPillIcon(FactoryStyle.labeledStatusIcon(status, color))
}

@Composable
internal fun WorkCardScreen(
    card: WorkCard,
    lines: List<WorkPreviewLine> = emptyList(),
    open: () -> Unit,
    accept: () -> Unit = {},
    inspect: (() -> Unit)? = null,
) {
    WorkCardScreen(
        card,
        lines,
        AndroidWorkCardResources,
        workMotionEnabled(),
        open,
        accept,
        inspect,
        androidx.compose.ui.res.stringResource(R.string.overview_relations_select),
    )
}

@Composable
internal fun workMotionEnabled(): Boolean = remember { ValueAnimator.areAnimatorsEnabled() }

@Composable
internal fun workAlpha(working: Boolean): Float = workAlpha(working, workMotionEnabled())

@Composable
internal fun workRotation(working: Boolean): Float = workRotation(working, workMotionEnabled())
