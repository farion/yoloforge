package dev.yoloforge.mobile

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/** Disabled actions explain themselves on a short tap as well as native hover/long press. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ActionHelp(
    label: String,
    blocked: String?,
    modifier: Modifier = Modifier,
    tooltipContent: (@Composable () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val state = rememberTooltipState()
    val scope = rememberCoroutineScope()
    // TooltipBox applies its modifier to an inner anchor. Row weights belong on the direct child.
    Box(modifier, propagateMinConstraints = true) {
        TooltipBox(
            positionProvider =
                TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
            tooltip = {
                PlainTooltip(maxWidth = if (tooltipContent != null) 664.dp else 200.dp) {
                    if (tooltipContent != null) tooltipContent() else Text(blocked ?: label)
                }
            },
            state = state,
            modifier =
                if (blocked == null) Modifier
                else
                    Modifier.pointerInput(blocked) {
                        // Disabled clickables still consume touch events in Main. Observe
                        // short taps in Initial without stealing events from scrolling or
                        // TooltipBox's existing long-press and hover handlers.
                        awaitEachGesture {
                            val down = awaitFirstDown(pass = PointerEventPass.Initial)
                            val up = waitForUpOrCancellation(pass = PointerEventPass.Initial)
                            if (
                                up != null &&
                                    up.uptimeMillis - down.uptimeMillis <
                                        viewConfiguration.longPressTimeoutMillis
                            ) {
                                scope.launch { state.show() }
                            }
                        }
                    },
            content = content,
        )
    }
}
