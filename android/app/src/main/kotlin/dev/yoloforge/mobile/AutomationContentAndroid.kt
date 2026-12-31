package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.painterResource

/**
 * Binds the shared timeline to existing Android icons, motion settings and conversation actions.
 */
@Composable
internal fun AutomationBlockScreen(
    key: String,
    title: String,
    content: AutomationPreview,
    statusColor: Int,
    expandedKeys: MutableSet<String>,
    fullLabel: String,
    full: (() -> Unit)?,
    deterministic: Boolean = false,
) {
    AutomationBlockScreen(
        key,
        title,
        content,
        statusColor,
        expandedKeys,
        fullLabel,
        full,
        deterministic,
        disclosurePainter = { open ->
            painterResource(if (open) R.drawable.ic_minus else R.drawable.ic_plus)
        },
        factoryPainter = { painterResource(R.drawable.ic_factory) },
        statusPill = { label, color -> ComposeStatusPill(label, color) },
    )
}

@Composable
internal fun FactoryTimelineScreen(
    text: String,
    handoff: Boolean,
    actionLabel: String? = null,
    action: (() -> Unit)? = null,
    deterministic: Boolean = false,
) {
    FactoryTimelineScreen(
        text,
        handoff,
        actionLabel,
        action,
        deterministic,
        factoryPainter = { painterResource(R.drawable.ic_factory) },
    )
}

@Composable
internal fun FactoryTimelineActionScreen(
    title: String,
    running: Boolean,
    deterministic: Boolean = false,
    statusColor: Int = FactoryColors.BLUE,
    action: () -> Unit,
) {
    FactoryTimelineActionScreen(
        title,
        deterministic,
        statusColor,
        action,
        factoryPainter = { painterResource(R.drawable.ic_factory) },
        statusPill = { label, color -> ComposeStatusPill(label, color) },
        conversationAction = { ConversationActionScreen(title, null, false, running, action) },
    )
}
