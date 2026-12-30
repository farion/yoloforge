package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.sp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SubmittedPromptScreen(content: SubmittedPromptContent, preview: (Int) -> Unit, delivery: (String) -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        ComposerAttachments(content.images, emptyList(), false, preview, {}, content.transferring)
        if (content.transferring) SubmittedPromptText(stringResource(R.string.prompt_transferring), FactoryStyle.MUTED, 13)
        SelectionContainer {
            Column {
                for (file in content.files) SubmittedPromptText(file, FactoryStyle.MUTED, 13)
            }
        }
        content.delivery?.let { status ->
            if (status.actions.isNotEmpty()) {
                val blocked = if (status.pending) stringResource(R.string.prompt_delivery_pending) else status.blocked
                FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    SubmittedPromptText(stringResource(status.mode), FactoryStyle.MUTED, 11)
                    for (action in status.actions) {
                        val label = stringResource(action.label)
                        TooltipBox(
                            positionProvider = TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
                            tooltip = { PlainTooltip { Text(blocked ?: label) } },
                            state = rememberTooltipState(),
                        ) {
                            IconButton(
                                onClick = { delivery(action.wire) }, enabled = blocked == null,
                                modifier = Modifier.semantics { if (blocked != null) stateDescription = blocked },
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
private fun SubmittedPromptText(text: String, color: Int, size: Int) {
    Text(text, color = Color(color), style = TextStyle(
        fontFamily = FontFamily.Monospace, fontSize = size.sp,
        platformStyle = PlatformTextStyle(includeFontPadding = false),
    ))
}
