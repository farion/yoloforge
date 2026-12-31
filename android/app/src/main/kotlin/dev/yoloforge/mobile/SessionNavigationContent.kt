package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.painterResource

@Composable
internal fun SessionNavigationContent(
    state: SessionFamilyNavigation,
    select: (String?) -> Unit,
    shell: (String) -> Unit,
    more: () -> Unit,
) {
    SessionNavigationScreen(
        state,
        painterResource(R.drawable.ic_robot),
        painterResource(R.drawable.ic_terminal_window),
        { status -> painterResource(status.drawable()) },
        { TranscriptDisclosureActivity() },
        select,
        shell,
        more,
    )
}

private fun NativeChildStatus.drawable() =
    when (this) {
        NativeChildStatus.Working,
        NativeChildStatus.Idle -> R.drawable.ic_clock
        NativeChildStatus.NeedsInput -> R.drawable.ic_chat_circle_text
        NativeChildStatus.Succeeded -> R.drawable.ic_check_circle
        NativeChildStatus.Failed -> R.drawable.ic_warning_circle
        NativeChildStatus.Interrupted -> R.drawable.ic_pause_circle
        NativeChildStatus.Removed,
        NativeChildStatus.Archived -> R.drawable.ic_cpu
    }
