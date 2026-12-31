package dev.yoloforge.mobile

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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** A null detail denotes an interruption with selectable heading only. */
data class TranscriptNoticeContent(val heading: String, val detail: String?, val color: Int) {
    val summary: String
        get() =
            if (detail == null) heading
            else "$heading · ${detail.replace(Regex("\\s+"), " ").trim()}"
}

@Composable
fun TranscriptNoticeScreen(
    state: TranscriptNoticeContent,
    openLabel: String,
    dialogTitle: String,
    closeLabel: String,
    diagnostics: () -> String,
) {
    if (state.detail == null) {
        SelectionContainer { NoticeText(state.heading, state.color) }
        return
    }
    var technical by remember(state) { mutableStateOf<String?>(null) }
    Text(
        state.summary,
        modifier =
            Modifier.fillMaxWidth().clickable(onClickLabel = openLabel) {
                technical = diagnostics()
            },
        color = Color(state.color),
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        style = TranscriptTypography.body,
    )
    if (technical != null) {
        AlertDialog(
            onDismissRequest = { technical = null },
            title = { Text(dialogTitle) },
            text = {
                SelectionContainer {
                    Column(
                        Modifier.verticalScroll(rememberScrollState())
                            .background(Color.Black)
                            .padding(12.dp)
                    ) {
                        NoticeText(state.heading, FactoryColors.TEXT)
                        NoticeText(requireNotNull(technical), FactoryColors.TEXT)
                    }
                }
            },
            confirmButton = { TextButton(onClick = { technical = null }) { Text(closeLabel) } },
        )
    }
}

@Composable
private fun NoticeText(text: String, color: Int) {
    Text(text, color = Color(color), style = TranscriptTypography.body)
}
