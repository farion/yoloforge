package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class IntentPromptContent(val original: String, val blocks: List<RichTranscriptBlock>?) {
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
fun IntentPromptScreen(
    content: IntentPromptContent,
    richText: @Composable (List<RichTranscriptBlock>) -> Unit,
) {
    val original = content.original
    val blocks = content.blocks
    Column(
        Modifier.fillMaxWidth()
            .background(Color(FactoryColors.CELL))
            .padding(horizontal = 12.dp, vertical = 10.dp)
    ) {
        if (blocks != null) richText(blocks)
        else
            SelectionContainer {
                val blank = TextPolicy.trim(original).isEmpty()
                Text(
                    if (blank) "Kein Prompt hinterlegt." else original,
                    color = Color(if (blank) FactoryColors.MUTED else FactoryColors.TEXT),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 15.sp,
                )
            }
    }
}

@Composable
fun IntentLiteralScreen(text: String, color: Int = FactoryColors.TEXT) {
    SelectionContainer { Text(text, color = Color(color), fontSize = 15.sp) }
}

@Composable
fun IntentMetadataScreen(text: String) {
    Text(text, color = Color(FactoryColors.MUTED), fontStyle = FontStyle.Italic, fontSize = 15.sp)
}

data class IntentHistoryRow(
    val entry: IntentHistoryEntry,
    val factoryLabel: String?,
    val open: (() -> Unit)?,
)

@Composable
fun IntentHistoryScreen(
    state: IntentDetailHistory,
    rows: List<IntentHistoryRow>,
    load: () -> Unit,
    factoryBackground: Int,
    factoryIcon: @Composable (Int) -> Unit,
) {
    Column {
        for (row in rows) {
            val color =
                when (row.entry.level) {
                    "error" -> FactoryColors.RED
                    "warning" -> FactoryColors.AMBER
                    "user_action" -> FactoryColors.PURPLE
                    else -> FactoryColors.PETROL
                }
            val prompt = row.entry.factoryOrder == "prompt"
            val marker =
                if (!prompt) Modifier
                else
                    Modifier.background(Color(factoryBackground)).drawBehind {
                        drawRect(Color(FactoryColors.PETROL), size = Size(5.dp.toPx(), size.height))
                    }
            Column(
                marker
                    .fillMaxWidth()
                    .testTag("intent-history-row")
                    .padding(start = if (prompt) 12.dp else 0.dp, bottom = 8.dp)
            ) {
                if (prompt)
                    row.factoryLabel?.let {
                        Text(it, color = Color(FactoryColors.PETROL), fontSize = 14.sp)
                    }
                Row {
                    if (!prompt) factoryIcon(color)
                    SelectionContainer {
                        Text(row.entry.message, color = Color(color), fontSize = 15.sp)
                    }
                }
                row.open?.let { CollectionAction("OpenCode anzeigen", it) }
            }
        }
        if (state.loaded && rows.isEmpty())
            Text(
                "Noch keine Einträge.",
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 24.dp),
                color = Color(FactoryColors.MUTED),
            )
        state.error?.let { Text(it, color = Color(FactoryColors.RED)) }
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
