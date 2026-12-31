package dev.yoloforge.mobile

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue

@Composable
fun workAlpha(working: Boolean, motionEnabled: Boolean): Float {
    if (!working || !motionEnabled) return 1f
    val alpha by
        rememberInfiniteTransition(label = "Work activity")
            .animateFloat(
                1f,
                .44f,
                infiniteRepeatable(tween(700), RepeatMode.Reverse),
                label = "Work pulse",
            )
    return alpha
}

@Composable
fun workRotation(working: Boolean, motionEnabled: Boolean): Float {
    if (!working || !motionEnabled) return 0f
    val rotation by
        rememberInfiniteTransition(label = "Work rotation")
            .animateFloat(
                0f,
                360f,
                infiniteRepeatable(tween(2400, easing = LinearEasing)),
                label = "Work rotation angle",
            )
    return rotation
}
