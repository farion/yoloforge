package dev.yoloforge.mobile

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

@Composable
fun SyncCliContent(
    enabled: Boolean,
    changeEnabled: (Boolean) -> Unit,
    feed: SyncCliFeed,
    message: String,
    copyOutput: (String) -> Unit = {},
) {
    var expanded by remember { mutableStateOf(false) }
    var source by remember { mutableStateOf<String?>(null) }
    Column(Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Live-CLI", Modifier.weight(1f), color = Color(FactoryColors.TEXT))
            Switch(
                checked = enabled,
                onCheckedChange = changeEnabled,
                modifier = Modifier.semantics { contentDescription = "Live-CLI" },
            )
        }
        if (enabled) {
            if (message.isNotEmpty()) Text(message, color = Color(FactoryColors.MUTED))
            if (feed.truncated)
                Text(
                    "Protokollgrenze erreicht: Ältere Ausgabe ist nicht mehr verfügbar.",
                    color = Color(FactoryColors.AMBER),
                )
            if (expanded) {
                Row(Modifier.horizontalScroll(rememberScrollState())) {
                    for (device in listOf<String?>(null) + feed.sources()) {
                        FilterChip(
                            selected = source == device,
                            onClick = { source = device },
                            label = { Text(device ?: "Alle Geräte") },
                            modifier = Modifier.padding(end = 6.dp),
                        )
                    }
                }
                TextButton(
                    onClick = {
                        copyOutput(feed.visible(source).joinToString("\n") { it.formatted() })
                    }
                ) {
                    Text("Ausgabe kopieren")
                }
                key(feed.generation, source) { SyncCliOutput(feed, source) }
            } else {
                SelectionContainer {
                    Column {
                        for (line in feed.preview()) Text(
                            "${line.source} · ${line.text}",
                            color = Color(FactoryColors.TEXT),
                            fontFamily = FontFamily.Monospace,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            TextButton(onClick = { expanded = !expanded }) {
                Text(if (expanded) "Protokoll einklappen" else "Protokoll aufklappen")
            }
        }
    }
}

@Composable
private fun SyncCliOutput(feed: SyncCliFeed, source: String?) {
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val rows =
        remember(feed, source) {
            feed.lines
                .withIndex()
                .filter { (_, line) -> source == null || line.source == source }
                .asReversed()
        }
    val following by
        remember(list) {
            derivedStateOf {
                list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset == 0
            }
        }
    // Capture before the updated rows are measured, as in ComponentLogScreen.
    LaunchedEffect(feed.cursor, source) { if (following && rows.isNotEmpty()) list.scrollToItem(0) }
    Column {
        if (!following)
            TextButton(onClick = { scope.launch { list.scrollToItem(0) } }) {
                Text("Ausgabe mitlaufen lassen")
            }
        LazyColumn(
            state = list,
            reverseLayout = true,
            modifier = Modifier.fillMaxWidth().height(300.dp).testTag("sync-cli-output"),
        ) {
            items(rows, key = { feed.firstLineIndex + it.index }) { (_, line) ->
                SelectionContainer {
                    Text(
                        line.formatted(),
                        color = Color(FactoryColors.TEXT),
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
        }
    }
}
