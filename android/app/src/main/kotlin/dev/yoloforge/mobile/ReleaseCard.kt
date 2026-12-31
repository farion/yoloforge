package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.painterResource

@Composable
internal fun ReleaseCard(
    title: String,
    status: String,
    color: Int,
    metadata: String,
    canFix: Boolean,
    fixBlocked: String?,
    open: () -> Unit,
    fix: () -> Unit,
) {
    ReleaseCardScreen(
        title,
        status,
        color,
        metadata,
        if (canFix) painterResource(R.drawable.ic_robot) else null,
        statusPillIcon(FactoryStyle.labeledStatusIcon(status, color)),
        workMotionEnabled(),
        fixBlocked,
        open,
        fix,
    )
}
