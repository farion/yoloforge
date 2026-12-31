package dev.yoloforge.mobile

import android.animation.ValueAnimator
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource

/** Neutral Compose placeholder. Creating/recomposing it performs no I/O. */
internal class ContentSkeleton
@JvmOverloads
constructor(context: Context, private val kind: SkeletonKind = SkeletonKind.ROWS) :
    AbstractComposeView(context) {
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
internal fun SkeletonScreen(kind: SkeletonKind) {
    SkeletonScreen(
        kind = kind,
        motion = remember { ValueAnimator.areAnimatorsEnabled() },
        label = stringResource(R.string.content_loading),
        panelColor = Color(FactoryStyle.CELL),
    )
}
