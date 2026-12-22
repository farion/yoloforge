package dev.yoloforge.mobile

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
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
import kotlinx.coroutines.launch

/** Disabled actions explain themselves on a short tap as well as native hover/long press. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ActionHelp(label: String, blocked: String?, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val state = rememberTooltipState()
    val scope = rememberCoroutineScope()
    TooltipBox(
        positionProvider = TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = { PlainTooltip { Text(blocked ?: label) } },
        state = state,
        modifier = if (blocked == null) modifier else modifier.pointerInput(blocked) {
            // Disabled clickable children still consume touch events in the Main pass.
            // Observe short taps before them; TooltipBox retains long press/hover handling.
            awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                val up = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                    waitForUpOrCancellation(pass = PointerEventPass.Initial)
                }
                if (up != null) scope.launch { state.show() }
            }
        },
        content = content,
    )
}
