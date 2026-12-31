package dev.yoloforge.mobile

import android.animation.ValueAnimator
import android.content.Context
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import kotlin.math.PI
import kotlin.math.sin

/** Neutral Compose placeholder. Creating/recomposing it performs no I/O. */
internal class ContentSkeleton
@JvmOverloads
constructor(context: Context, private val kind: Kind = Kind.ROWS) : AbstractComposeView(context) {
    enum class Kind {
        ROWS,
        CARDS,
        AGENTS,
        INTENTS,
        CHATS,
        OVERVIEW,
        INFRASTRUCTURE,
        FORM,
        HISTORY,
    }

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        SkeletonScreen(kind)
    }
}

@Composable
internal fun SkeletonScreen(kind: ContentSkeleton.Kind) {
    val motion = remember { ValueAnimator.areAnimatorsEnabled() }
    val phase =
        if (motion) {
            val phase by
                rememberInfiniteTransition(label = "Skeleton pulse")
                    .animateFloat(
                        0f,
                        (2 * PI).toFloat(),
                        infiniteRepeatable(tween(2400, easing = LinearEasing)),
                        label = "Skeleton tone",
                    )
            phase
        } else 0f
    val pulse = if (motion) sin(phase) * .5f + .5f else .5f
    val tone = 43 + (pulse * 10).toInt()
    val label = stringResource(R.string.content_loading)
    Canvas(Modifier.fillMaxSize().semantics { contentDescription = label }) {
        val color = Color(tone, tone + 5, tone + 12)
        for (shape in SkeletonGeometry.layout(kind, size.width / density, size.height / density)) {
            drawRoundRect(
                if (shape.panel) Color(FactoryStyle.CELL) else color,
                Offset(shape.x * density, shape.y * density),
                Size(shape.width * density, shape.height * density),
                CornerRadius(shape.radius * density),
            )
        }
    }
}
