package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

internal interface QuestionReplyEvents {
    fun togglePrompt(version: String)

    fun selectTab(version: String, index: Int)

    fun selectOption(version: String, value: String, custom: Boolean)
}

@Composable
internal fun QuestionReplyScreen(state: QuestionReplyUiState?, events: QuestionReplyEvents) {
    if (state == null) return
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (state.promptToggle) {
            TextButton(onClick = { events.togglePrompt(state.version) }) {
                Text(if (state.writingPrompt) "Zur Frage" else "Prompt schreiben")
            }
            if (state.writingPrompt) return@Column
        }
        if (state.tabs.isNotEmpty()) ReplyTabs(state, events)
        if (state.review != null) {
            for (preview in state.review) Text(preview, color = MaterialTheme.colorScheme.onSurface)
        } else {
            Text(
                titleAndBody(state.heading),
                Modifier.padding(vertical = 8.dp),
                color = MaterialTheme.colorScheme.onSurface,
            )
            for (option in state.options) {
                Row(
                    Modifier.fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .toggleable(
                            value = option.selected,
                            enabled = !state.locked,
                            role = if (state.multiple) Role.Checkbox else Role.RadioButton,
                            onValueChange = {
                                events.selectOption(state.version, option.value, option.custom)
                            },
                        ),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (state.multiple)
                        Checkbox(option.selected, onCheckedChange = null, enabled = !state.locked)
                    else RadioButton(option.selected, onClick = null, enabled = !state.locked)
                    Text(
                        titleAndBody(option.label),
                        Modifier.padding(start = 12.dp),
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                }
            }
        }
    }
}

@Composable
private fun ReplyTabs(state: QuestionReplyUiState, events: QuestionReplyEvents) {
    val scroll = rememberLazyListState()
    LaunchedEffect(state.version, state.index) {
        scroll.animateScrollToItem(state.index.coerceAtMost(state.tabs.size))
    }
    LazyRow(state = scroll, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        itemsIndexed(state.tabs) { index, tab ->
            val readiness =
                when (tab.state) {
                    QuestionReplyUiState.Readiness.READY -> R.string.question_reply_ready
                    QuestionReplyUiState.Readiness.OPEN -> R.string.question_reply_open
                    QuestionReplyUiState.Readiness.OPTIONAL -> R.string.question_reply_optional
                }
            FilterChip(
                selected = state.index == index,
                onClick = { events.selectTab(state.version, index) },
                label = {
                    Text(
                        stringResource(
                            R.string.question_reply_title,
                            stringResource(readiness),
                            tab.title,
                        )
                    )
                },
            )
        }
        item {
            FilterChip(
                selected = state.review != null,
                onClick = { events.selectTab(state.version, state.tabs.size) },
                label = { Text("Übersicht") },
            )
        }
    }
}

private fun titleAndBody(text: String): AnnotatedString {
    val titleEnd = text.indexOf('\n').let { if (it < 0) text.length else it }
    return AnnotatedString.Builder(text)
        .apply { if (titleEnd > 0) addStyle(SpanStyle(fontWeight = FontWeight.Bold), 0, titleEnd) }
        .toAnnotatedString()
}
