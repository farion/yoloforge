package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

internal class TranscriptNoticeView(context: Context) : AbstractComposeView(context) {
    private var notice: TranscriptNotice? = null
    private var expanded by mutableStateOf(false)
    private var key = ""
    private var expansion: MutableSet<String>? = null

    init {
        setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
    }

    @Composable
    override fun Content() {
        val state = notice ?: return
        YoloTheme {
            TranscriptNoticeScreen(state, expanded, {
                expanded = !expanded
                if (expanded) expansion?.add(key) else expansion?.remove(key)
            })
        }
    }

    fun textBlocks(): List<String> {
        val state = notice ?: return emptyList()
        return buildList {
            add(context.getString(state.title, *state.titleArguments.toTypedArray()))
            if (state.interrupted) return@buildList
            add(state.detail ?: context.getString(R.string.open_code_execution_failed))
            add(context.getString(R.string.open_code_details))
            if (expanded) {
                addAll(noticeFields(context, state))
                add(context.getString(R.string.open_code_open_technical_details))
            }
        }
    }

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> {
        val state = notice ?: return emptyList()
        val blocks = textBlocks()
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        for (index in blocks.indices.reversed()) {
            if (result.size >= 3) break
            val color = when {
                index == 0 -> state.color
                index == 1 -> FactoryStyle.TEXT
                expanded && index == blocks.lastIndex -> FactoryStyle.BLUE
                else -> FactoryStyle.MUTED
            }
            val text = blocks[index]
            var end = text.length
            while (end > 0 && result.size < 3) {
                var start = end
                while (start > 0 && text[start - 1] != '\n' && text[start - 1] != '\r') start--
                val line = text.substring(start, end)
                if (!TextPolicy.blank(line)) result.addFirst(OpenCodeTranscript.PreviewLine(line, color, false))
                end = start - 1
            }
        }
        return result.toList()
    }

    companion object {
        @JvmStatic
        fun create(context: Context, notice: TranscriptNotice, expansion: MutableSet<String>, key: String): TranscriptNoticeView =
            TranscriptNoticeView(context).apply {
                this.notice = notice
                this.key = key
                this.expansion = expansion
                expanded = key in expansion
            }
    }
}

@Composable
internal fun TranscriptNoticeScreen(state: TranscriptNotice, expanded: Boolean, toggle: () -> Unit) {
    val context = LocalContext.current
    val heading = stringResource(state.title, *state.titleArguments.toTypedArray())
    if (state.interrupted) {
        SelectionContainer { NoticeText(heading, state.color) }
        return
    }
    var technical by remember(state) { mutableStateOf<String?>(null) }
    Column(Modifier.fillMaxWidth().background(Color(state.background)).padding(horizontal = 14.dp)) {
        SelectionContainer {
            Column {
                if (state.retryAt != null) NoticeText(" ", FactoryStyle.TEXT)
                NoticeText(heading, state.color)
                NoticeText(state.detail ?: stringResource(R.string.open_code_execution_failed), FactoryStyle.TEXT)
            }
        }
        TextButton(onClick = toggle, modifier = Modifier.semantics {
            stateDescription = if (expanded) "ausgeklappt" else "eingeklappt"
        }) {
            Icon(painterResource(if (expanded) R.drawable.ic_minus else R.drawable.ic_plus), null, Modifier.size(16.dp))
            Spacer(Modifier.width(8.dp))
            Text(stringResource(R.string.open_code_details))
        }
        if (expanded) {
            SelectionContainer {
                Column { for (field in noticeFields(context, state)) NoticeText(field, FactoryStyle.MUTED) }
            }
            TextButton(onClick = { technical = TranscriptDiagnostics.fields(state.payload) }) {
                Text(stringResource(R.string.open_code_open_technical_details), textDecoration = TextDecoration.Underline)
            }
        }
        if (state.retryAt != null) NoticeText(" ", FactoryStyle.TEXT)
    }
    if (technical != null) {
        AlertDialog(
            onDismissRequest = { technical = null },
            title = { Text(stringResource(R.string.open_code_technical_details)) },
            text = {
                SelectionContainer {
                    Column(Modifier.verticalScroll(rememberScrollState()).background(Color.Black).padding(12.dp)) {
                        NoticeText(heading, FactoryStyle.TEXT)
                        NoticeText(requireNotNull(technical), FactoryStyle.TEXT)
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { technical = null }) { Text(stringResource(R.string.open_code_close_technical_details)) }
            },
        )
    }
}

private fun noticeFields(context: Context, state: TranscriptNotice): List<String> = buildList {
    state.retryAt?.let {
        val date = SimpleDateFormat("dd.MM.yyyy HH:mm:ss", Locale.ROOT).format(Date(it))
        add(context.getString(R.string.open_code_retry_at, date))
    }
    if (state.errorType.isNotEmpty()) add(context.getString(R.string.open_code_error_type, state.errorType))
    state.status?.let { add(context.getString(R.string.open_code_http_status, it)) }
}

@Composable
private fun NoticeText(text: String, color: Int) {
    Text(text, color = Color(color), style = TextStyle(
        fontFamily = FontFamily.Monospace, fontSize = 14.sp,
        platformStyle = PlatformTextStyle(includeFontPadding = false),
    ))
}
