package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Call-list data only: never lay out output, errors, or patch bodies here. */
data class CompactToolCall(val name: String, val input: String, val status: String) {
    val text: String
        get() = "$name $input".trimEnd()

    companion object
}

data class ToolCardLine(
    val text: String,
    val color: Int = FactoryColors.MUTED,
    val bold: Boolean = false,
    val indent: Int = 0,
    val active: Boolean = false,
    val code: List<TranscriptCodeLine>? = null,
    val fileRead: Boolean = false,
    val key: String = "",
)

data class ToolCardState(val lines: List<ToolCardLine>, val cut: Boolean) {
    fun textBlocks(): List<String> =
        lines.flatMap { line -> line.code?.map { it.text } ?: listOf(line.text) }
}

@Composable
fun CompactToolCallScreen(
    platform: TranscriptPlatform,
    call: CompactToolCall,
    active: Boolean,
    open: (() -> Unit)?,
    background: Boolean = false,
) {
    val interaction = remember { MutableInteractionSource() }
    val hovered by interaction.collectIsHoveredAsState()
    val focused by interaction.collectIsFocusedAsState()
    val color = Color(if (hovered || focused) FactoryColors.TEXT else FactoryColors.MUTED)
    // Measure with the same inherited typography as Text, including its letter spacing.
    val textStyle = LocalTextStyle.current.copy(fontFamily = FontFamily.Monospace, fontSize = 14.sp)
    val spaces = rememberTextMeasurer().measure("  ", textStyle)
    val indent = with(LocalDensity.current) { spaces.size.width.toDp() }
    Row(
        Modifier.fillMaxWidth()
            .clickable(enabled = open != null, interactionSource = interaction, indication = null) {
                open?.invoke()
            }
            .padding(start = 14.dp + indent, end = 14.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(0.dp, 17.dp).wrapContentWidth(Alignment.Start, unbounded = true)) {
            Box(Modifier.offset(x = (-24).dp).size(16.dp, 17.dp)) {
                if (active) TranscriptActivityMark(platform)
                else {
                    val (icon, color) =
                        when (call.status) {
                            "error",
                            "failed" -> TranscriptIcon.Error to FactoryColors.RED
                            "completed",
                            "success" -> TranscriptIcon.Success to FactoryColors.GREEN
                            else -> TranscriptIcon.Clock to FactoryColors.AMBER
                        }
                    Icon(
                        platform.painter(icon),
                        call.status,
                        Modifier.size(16.dp),
                        tint = Color(color),
                    )
                }
            }
        }
        if (background) {
            val label = platform.backgroundTaskLabel()
            ActionHelp(label, null) {
                Icon(
                    platform.painter(TranscriptIcon.Stack),
                    label,
                    Modifier.padding(end = 8.dp).size(16.dp),
                    tint = Color(FactoryColors.MUTED),
                )
            }
        }
        Text(
            call.name,
            color = color,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = textStyle,
        )
        Text(
            call.input,
            Modifier.weight(1f).padding(start = 8.dp),
            color = color,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
            style = textStyle,
        )
    }
}

@Composable
fun ToolCardScreen(
    fullToolLabel: String,
    state: ToolCardState,
    active: Boolean,
    background: Int,
    open: (() -> Unit)?,
    section: Boolean = false,
) {
    Column(Modifier.fillMaxWidth()) {
        SelectionContainer {
            val content: @Composable androidx.compose.foundation.layout.ColumnScope.() -> Unit = {
                for (line in state.lines) {
                    if (line.code != null) {
                        val modifier =
                            Modifier.fillMaxWidth().let {
                                if (line.fileRead)
                                    it.background(Color(FactoryColors.BLUE)).padding(start = 3.dp)
                                else it
                            }
                        Column(modifier.background(Color(background))) {
                            TranscriptCodeBlock(
                                RichTranscriptBlock.Code(line.code, line.color, false)
                            )
                        }
                    } else {
                        Row(Modifier.fillMaxWidth().padding(start = line.indent.dp)) {
                            if (line.active && active) TranscriptActivityMark()
                            ToolText(line)
                        }
                    }
                }
            }
            if (section)
                Column(Modifier.fillMaxWidth().padding(horizontal = 14.dp), content = content)
            else
                TranscriptBox(
                    "transcript-tool",
                    Modifier.background(Color(background)),
                    14.dp,
                    content,
                )
        }
        if (state.cut && open != null) {
            TextButton(onClick = open, modifier = Modifier.padding(horizontal = 14.dp)) {
                Text(fullToolLabel)
            }
        }
    }
}

@Composable
private fun ToolText(line: ToolCardLine) {
    Text(
        line.text,
        color = Color(line.color),
        style =
            TranscriptTypography.body.copy(
                fontWeight = if (line.bold) FontWeight.Bold else FontWeight.Normal
            ),
    )
}
