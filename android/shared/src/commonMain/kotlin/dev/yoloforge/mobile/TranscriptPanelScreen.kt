package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

sealed interface TranscriptPanelPart {
    data class Text(
        val text: String,
        val color: Int,
        val selectable: Boolean = true,
        val badge: Boolean = false,
    ) : TranscriptPanelPart

    data class Rich(val blocks: List<RichTranscriptBlock>) : TranscriptPanelPart
}

fun List<TranscriptPanelPart>.panelTextBlocks(): List<String> = flatMap {
    when (it) {
        is TranscriptPanelPart.Text -> listOf(it.text)
        is TranscriptPanelPart.Rich -> TranscriptRichTextProjection.textBlocks(it.blocks)
    }
}

@Composable
fun TranscriptPanelScreen(
    platform: TranscriptPlatform,
    parts: List<TranscriptPanelPart>,
    subagent: Boolean = false,
    subagentStart: Boolean = false,
    open: (() -> Unit)? = null,
    richText: @Composable (List<RichTranscriptBlock>) -> Unit,
) {
    if (subagent) {
        TranscriptBox(
            if (subagentStart) "subagent-start-box" else "subagent-result-box",
            Modifier.background(Color(FactoryColors.SUBAGENT_BACKGROUND)).drawBehind {
                drawRect(
                    Color(FactoryColors.SUBAGENT_ACCENT),
                    size = Size(6.dp.toPx(), size.height),
                )
            },
            16.dp,
        ) {
            val headerSize = 1
            Column(
                Modifier.then(if (open == null) Modifier else Modifier.clickable(onClick = open))
            ) {
                PanelParts(parts.take(headerSize), richText)
            }
            var expanded by rememberSaveable { mutableStateOf(false) }
            val caption = platform.subagentLabel(subagentStart)
            TranscriptDisclosureScreen(
                platform,
                TranscriptDisclosureState(
                    AnnotatedString(caption),
                    expanded,
                    false,
                    false,
                    null,
                    caption,
                ),
            ) {
                expanded = !expanded
            }
            if (expanded) {
                Spacer(Modifier.height(transcriptLineHeight()))
                PanelParts(parts.drop(headerSize), richText)
            }
        }
        return
    }
    PanelParts(parts, richText)
}

@Composable
private fun PanelParts(
    parts: List<TranscriptPanelPart>,
    richText: @Composable (List<RichTranscriptBlock>) -> Unit,
) {
    Column(Modifier.fillMaxWidth()) {
        for (part in parts) when (part) {
            is TranscriptPanelPart.Rich -> richText(part.blocks)
            is TranscriptPanelPart.Text -> {
                if (part.badge) {
                    Text(
                        part.text,
                        Modifier.align(Alignment.End)
                            .padding(bottom = 4.dp)
                            .background(
                                Color(FactoryColors.pillFill(part.color)),
                                RoundedCornerShape(6.dp),
                            )
                            .padding(horizontal = 9.dp, vertical = 4.dp),
                        color = Color.White,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else if (part.selectable) SelectionContainer { PanelText(part) }
                else PanelText(part)
            }
        }
    }
}

@Composable
private fun PanelText(part: TranscriptPanelPart.Text) {
    Text(part.text, color = Color(part.color), style = TranscriptTypography.body)
}
