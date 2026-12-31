package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class ComponentLogUiState(
    val sources: List<ComponentLogSource>,
    val selected: String,
    val rows: List<ComponentLogEntry>,
    val online: Boolean,
    val loading: Boolean,
) {
    val initial
        get() = online && loading && rows.isEmpty()
}

private class LogRowsKey(private val rows: List<ComponentLogEntry>) {
    override fun equals(other: Any?) = other is LogRowsKey && rows === other.rows

    // The snapshots are immutable; avoid traversing the history for an effect key.
    override fun hashCode() = rows.size
}

@Composable
fun ComponentLogScreen(
    state: ComponentLogUiState,
    formatTime: (Long) -> String,
    skeleton: @Composable (SkeletonKind) -> Unit,
    select: (String) -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    val list = key(state.selected) { rememberLazyListState() }
    val names = remember(state.sources) { state.sources.associate { it.key to it.label } }
    // Rows are newest-first in the model. Reverse layout puts index 0 at the bottom,
    // including on first load, without copying or sorting the full history.
    // Away from the bottom stable keys preserve the visible row and pixel offset.
    // Capture before the updated rows are measured: stable-key anchoring can move
    // index 0 to index 1 during that measure even though the reader was at bottom.
    val atBottom =
        remember(list) {
                derivedStateOf {
                    list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset == 0
                }
            }
            .value
    LaunchedEffect(LogRowsKey(state.rows), state.selected) { if (atBottom) list.scrollToItem(0) }
    Column(Modifier.fillMaxSize().padding(10.dp)) {
        Box {
            OutlinedButton(
                onClick = { menu = true },
                shape = FactoryControlShape,
                modifier =
                    Modifier.fillMaxWidth().semantics { contentDescription = "Log-Komponente" },
            ) {
                Text(ComponentLogProjection.sourceLabel(state.sources, state.selected))
            }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                state.sources.forEach { source ->
                    DropdownMenuItem(
                        text = { Text(source.label) },
                        onClick = {
                            menu = false
                            select(source.key)
                        },
                    )
                }
            }
        }
        Box(Modifier.fillMaxWidth().weight(1f).background(Color.Black)) {
            when {
                state.initial ->
                    Box(Modifier.fillMaxWidth().height(144.dp)) { skeleton(SkeletonKind.HISTORY) }
                state.rows.isEmpty() ->
                    Text(
                        "Keine Logeinträge für diese Auswahl.",
                        Modifier.padding(10.dp),
                        color = Color(FactoryColors.MUTED),
                        fontFamily = FontFamily.Monospace,
                        fontSize = 14.sp,
                    )
                else ->
                    LazyColumn(
                        state = list,
                        reverseLayout = true,
                        modifier =
                            Modifier.fillMaxSize().padding(10.dp).testTag("component-log-rows"),
                    ) {
                        items(state.rows, key = ComponentLogEntry::key) { entry ->
                            SelectionContainer {
                                Text(
                                    ComponentLogProjection.rawLine(
                                        entry,
                                        names[entry.source],
                                        formatTime,
                                    ),
                                    color = Color(FactoryColors.TEXT),
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 14.sp,
                                )
                            }
                        }
                    }
            }
        }
    }
}
