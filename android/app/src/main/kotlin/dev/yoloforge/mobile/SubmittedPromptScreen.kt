package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SubmittedPromptScreen(
    content: SubmittedPromptContent,
    preview: (Int) -> Unit,
    delivery: (String) -> Unit,
) {
    Column(Modifier.fillMaxWidth()) {
        ComposerAttachments(
            AndroidComposerPlatform,
            content.images,
            emptyList(),
            false,
            preview,
            {},
            content.transferring,
        )
        if (content.transferring)
            SubmittedPromptText(
                stringResource(R.string.prompt_transferring),
                FactoryStyle.MUTED,
                13,
            )
        SelectionContainer {
            Column { for (file in content.files) SubmittedPromptText(file, FactoryStyle.MUTED, 13) }
        }
        content.delivery?.let { status ->
            val attempt = status.feedback?.value
            if (attempt != null) {
                DeliveryStatus(attempt) { delivery(attempt.action) }
            } else if (status.actions.isNotEmpty()) {
                val blocked =
                    if (status.pending) stringResource(R.string.prompt_delivery_pending)
                    else status.blocked
                Row(
                    Modifier.fillMaxWidth().height(48.dp),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        stringResource(status.mode),
                        Modifier.weight(1f, fill = false),
                        Color(FactoryStyle.MUTED),
                        fontSize = 11.sp,
                        lineHeight = 14.sp,
                    )
                    for (action in status.actions) {
                        val label = stringResource(action.label)
                        TooltipBox(
                            positionProvider =
                                TooltipDefaults.rememberTooltipPositionProvider(
                                    TooltipAnchorPosition.Above
                                ),
                            tooltip = { PlainTooltip { Text(blocked ?: label) } },
                            state = rememberTooltipState(),
                        ) {
                            IconButton(
                                onClick = { delivery(action.wire) },
                                enabled = blocked == null,
                                modifier =
                                    Modifier.semantics {
                                        if (blocked != null) stateDescription = blocked
                                    },
                            ) {
                                Icon(painterResource(action.icon), label)
                            }
                        }
                    }
                }
            }
            if (status.error.isNotEmpty()) {
                SelectionContainer { SubmittedPromptText(status.error, FactoryStyle.RED, 13) }
            }
        }
    }
}

@Composable
private fun DeliveryStatus(attempt: DeliveryAttempt, retry: () -> Unit) {
    val accepted = attempt.phase == DeliveryPhase.Accepted
    val failed = attempt.phase == DeliveryPhase.Failed
    val color =
        Color(
            if (failed) FactoryStyle.RED
            else if (accepted) FactoryStyle.GREEN else FactoryStyle.BLUE
        )
    val label =
        if (failed) R.string.delivery_failed
        else
            when (attempt.action) {
                "interrupt" ->
                    if (accepted) R.string.delivery_accepted else R.string.delivery_sending
                "queue" -> if (accepted) R.string.delivery_queued else R.string.delivery_queuing
                "steer" -> if (accepted) R.string.delivery_steered else R.string.delivery_steering
                else -> if (accepted) R.string.delivery_cancelled else R.string.delivery_cancelling
            }
    Row(
        Modifier.fillMaxWidth().height(48.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (attempt.phase == DeliveryPhase.Sending) {
            CircularProgressIndicator(Modifier.size(16.dp), color, strokeWidth = 2.dp)
        } else {
            Icon(
                painterResource(if (failed) R.drawable.ic_warning_circle else R.drawable.ic_check),
                null,
                Modifier.size(16.dp),
                tint = color,
            )
        }
        Text(
            stringResource(label),
            Modifier.weight(1f, fill = false),
            color,
            fontSize = 12.sp,
            lineHeight = 15.sp,
        )
        if (failed)
            TextButton(onClick = retry) {
                Text(stringResource(R.string.delivery_retry), fontSize = 12.sp)
            }
    }
}

@Composable
private fun SubmittedPromptText(text: String, color: Int, size: Int) {
    Text(
        text,
        color = Color(color),
        style =
            TextStyle(
                fontFamily = FontFamily.Monospace,
                fontSize = size.sp,
                platformStyle = PlatformTextStyle(includeFontPadding = false),
            ),
    )
}
