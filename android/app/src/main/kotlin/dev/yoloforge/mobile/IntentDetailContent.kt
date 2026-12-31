package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal data class IntentPromptContent(
    val original: String,
    val blocks: List<RichTranscriptBlock>?,
) {
    companion object {
        fun from(original: String) =
            IntentPromptContent(
                original,
                if (TranscriptMarkdown.isPromptMarkdown(original))
                    TranscriptRichTextProjection.markdown(original)
                else null,
            )
    }
}

@Composable
internal fun IntentPromptScreen(content: IntentPromptContent) {
    val original = content.original
    val blocks = content.blocks
    Column(
        Modifier.fillMaxWidth()
            .background(Color(FactoryStyle.CELL))
            .padding(horizontal = 12.dp, vertical = 10.dp)
    ) {
        if (blocks != null) TranscriptRichText(blocks)
        else
            SelectionContainer {
                val blank = TextPolicy.trim(original).isEmpty()
                Text(
                    if (blank) "Kein Prompt hinterlegt." else original,
                    color = Color(if (blank) FactoryStyle.MUTED else FactoryStyle.TEXT),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 15.sp,
                )
            }
    }
}

@Composable
internal fun IntentLiteralScreen(text: String, color: Int = FactoryStyle.TEXT) {
    SelectionContainer { Text(text, color = Color(color), fontSize = 15.sp) }
}

@Composable
internal fun IntentMetadataScreen(text: String) {
    Text(text, color = Color(FactoryStyle.MUTED), fontStyle = FontStyle.Italic, fontSize = 15.sp)
}

@Composable
internal fun ConversationIdentityScreen(title: String, status: String, color: Int) {
    Column {
        Text(
            title,
            color = Color(FactoryStyle.TEXT),
            fontSize = 17.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        ComposeStatusPill(status, color, Modifier.padding(top = 8.dp, bottom = 6.dp))
    }
}

@Composable
internal fun FactoryAgentNoticeScreen(text: String) {
    Text(
        text,
        Modifier.fillMaxWidth()
            .background(Color(FactoryStyle.PANEL))
            .padding(horizontal = 13.dp, vertical = 11.dp),
        color = Color(FactoryStyle.MUTED),
        fontSize = 14.sp,
    )
}

internal data class IntentHistoryRow(
    val entry: IntentHistoryEntry,
    val factoryLabel: String?,
    val open: (() -> Unit)?,
)

@Composable
internal fun IntentHistoryScreen(
    state: IntentDetailReads,
    rows: List<IntentHistoryRow>,
    load: () -> Unit,
) {
    Column {
        for (row in rows) {
            val color =
                when (row.entry.level) {
                    "error" -> FactoryStyle.RED
                    "warning" -> FactoryStyle.AMBER
                    else -> FactoryStyle.PETROL
                }
            val prompt = row.entry.factoryOrder == "prompt"
            val marker =
                if (!prompt) Modifier
                else
                    Modifier.background(Color(FactoryStyle.FACTORY_BACKGROUND)).drawBehind {
                        drawRect(Color(FactoryStyle.PETROL), size = Size(5.dp.toPx(), size.height))
                    }
            Column(
                marker
                    .fillMaxWidth()
                    .testTag("intent-history-row")
                    .padding(start = if (prompt) 12.dp else 0.dp, bottom = 8.dp)
            ) {
                if (prompt)
                    row.factoryLabel?.let {
                        Text(it, color = Color(FactoryStyle.PETROL), fontSize = 14.sp)
                    }
                Row {
                    if (!prompt)
                        Icon(
                            painterResource(R.drawable.ic_factory),
                            "Factory",
                            Modifier.padding(end = 8.dp).size(14.dp),
                            tint = Color(color),
                        )
                    SelectionContainer {
                        Text(row.entry.message, color = Color(color), fontSize = 15.sp)
                    }
                }
                row.open?.let { CollectionAction("OpenCode anzeigen", it) }
            }
        }
        if (state.loaded && rows.isEmpty()) CollectionMessage("Noch keine Einträge.")
        state.historyError?.let { Text(it, color = Color(FactoryStyle.RED)) }
        if (state.before != null) {
            val title = if (state.loaded) "Ältere Einträge laden" else "Verlauf laden"
            val blocked = if (state.loading) "Der Intent-Verlauf wird gerade geladen." else null
            ActionHelp(title, blocked) {
                Button(
                    onClick = load,
                    shape = FactoryControlShape,
                    enabled = !state.loading,
                    modifier =
                        Modifier.semantics {
                            contentDescription = title
                            stateDescription = blocked.orEmpty()
                        },
                ) {
                    Text(title)
                }
            }
        }
    }
}
