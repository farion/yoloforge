package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal class TranscriptNoticeView(context: Context) : AbstractComposeView(context) {
    private var notice: TranscriptNotice? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        val state = notice ?: return
        YoloTheme { TranscriptNoticeScreen(state) }
    }

    fun textBlocks(): List<String> {
        val state = notice ?: return emptyList()
        val heading = context.getString(state.title, *state.titleArguments.toTypedArray())
        if (state.interrupted) return listOf(heading)
        return listOf(
            noticeLine(
                heading,
                state.detail ?: context.getString(R.string.open_code_execution_failed),
            )
        )
    }

    fun resolvedByModelOutput(): Boolean =
        (notice?.payload as? org.json.JSONObject)?.optString("message") != "Step interrupted"

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> {
        val state = notice ?: return emptyList()
        val blocks = textBlocks()
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        for (index in blocks.indices.reversed()) {
            if (result.size >= 3) break
            val color =
                when {
                    index == 0 -> state.color
                    index == 1 -> FactoryStyle.TEXT
                    else -> FactoryStyle.MUTED
                }
            val text = blocks[index]
            var end = text.length
            while (end > 0 && result.size < 3) {
                var start = end
                while (start > 0 && text[start - 1] != '\n' && text[start - 1] != '\r') start--
                val line = text.substring(start, end)
                if (!TextPolicy.blank(line))
                    result.addFirst(OpenCodeTranscript.PreviewLine(line, color, false))
                end = start - 1
            }
        }
        return result.toList()
    }

    companion object {
        fun create(context: Context, notice: TranscriptNotice): TranscriptNoticeView =
            TranscriptNoticeView(context).apply { this.notice = notice }
    }
}

@Composable
internal fun TranscriptNoticeScreen(state: TranscriptNotice) {
    val heading = stringResource(state.title, *state.titleArguments.toTypedArray())
    if (state.interrupted) {
        SelectionContainer { NoticeText(heading, state.color) }
        return
    }
    var technical by remember(state) { mutableStateOf<String?>(null) }
    Text(
        noticeLine(heading, state.detail ?: stringResource(R.string.open_code_execution_failed)),
        modifier =
            Modifier.fillMaxWidth().clickable(
                onClickLabel = stringResource(R.string.open_code_open_technical_details)
            ) {
                technical = TranscriptDiagnostics.fields(state.payload)
            },
        color = Color(state.color),
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        style =
            TextStyle(
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
                platformStyle = PlatformTextStyle(includeFontPadding = false),
            ),
    )
    if (technical != null) {
        AlertDialog(
            onDismissRequest = { technical = null },
            title = { Text(stringResource(R.string.open_code_technical_details)) },
            text = {
                SelectionContainer {
                    Column(
                        Modifier.verticalScroll(rememberScrollState())
                            .background(Color.Black)
                            .padding(12.dp)
                    ) {
                        NoticeText(heading, FactoryStyle.TEXT)
                        NoticeText(requireNotNull(technical), FactoryStyle.TEXT)
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { technical = null }) {
                    Text(stringResource(R.string.open_code_close_technical_details))
                }
            },
        )
    }
}

internal fun noticeLine(heading: String, detail: String): String =
    "$heading · ${detail.replace(Regex("\\s+"), " ").trim()}"

@Composable
private fun NoticeText(text: String, color: Int) {
    Text(
        text,
        color = Color(color),
        style =
            TextStyle(
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
                platformStyle = PlatformTextStyle(includeFontPadding = false),
            ),
    )
}
