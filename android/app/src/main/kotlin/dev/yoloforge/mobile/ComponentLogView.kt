package dev.yoloforge.mobile

import android.content.Context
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
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.ZoneId

internal data class ComponentLogUiState(
    val sources: List<ComponentLog.Source>,
    val selected: String,
    val rows: List<ComponentLog.Entry>,
    val names: Map<String, String>,
    val online: Boolean,
    val loading: Boolean,
    val hasOlder: Boolean,
) {
    val blocked: String?
        get() =
            if (!online) "Keine Verbindung zur Factory."
            else if (loading) "Logeinträge werden gerade geladen." else null

    val initial
        get() = online && loading && rows.isEmpty()
}

private class LogRowsKey(private val rows: List<ComponentLog.Entry>) {
    override fun equals(other: Any?) = other is LogRowsKey && rows === other.rows

    override fun hashCode() = System.identityHashCode(rows)
}

/**
 * Mounting boundary only. Filtering, console, selection, actions and scroll anchoring are Compose.
 */
internal class ComponentLogView(context: Context, private val log: ComponentLog) {
    private var state by mutableStateOf(project(log, false, false), referentialEqualityPolicy())
    val root =
        ComposeView(context).apply {
            setViewCompositionStrategy(
                ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
            )
            setContent {
                YoloTheme {
                    ComponentLogScreen(
                        state,
                        { selected ->
                            if (selected != log.selected) {
                                log.selected = selected
                                show(log, state.online, state.loading)
                            }
                        },
                    )
                }
            }
        }

    fun show(log: ComponentLog, online: Boolean, loading: Boolean) {
        state = project(log, online, loading)
    }

    fun availability(log: ComponentLog, online: Boolean, loading: Boolean) =
        show(log, online, loading)

    private fun project(log: ComponentLog, online: Boolean, loading: Boolean): ComponentLogUiState {
        val sources = log.sources()
        return ComponentLogUiState(
            sources,
            log.selected,
            log.entries(),
            sources.associate { it.key to it.label },
            online,
            loading,
            log.before != 0L && log.selected != ComponentLog.GUI,
        )
    }
}

@Composable
internal fun ComponentLogScreen(state: ComponentLogUiState, select: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val list = key(state.selected) { rememberLazyListState() }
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
                Text(
                    state.sources.firstOrNull { it.key == state.selected }?.label
                        ?: "Alle Komponenten"
                )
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
                    Box(Modifier.fillMaxWidth().height(144.dp)) {
                        SkeletonScreen(ContentSkeleton.Kind.HISTORY)
                    }
                state.rows.isEmpty() ->
                    Text(
                        "Keine Logeinträge für diese Auswahl.",
                        Modifier.padding(10.dp),
                        color = Color(FactoryStyle.MUTED),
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
                        items(state.rows, key = { "${it.source}/${it.sequence}" }) { entry ->
                            SelectionContainer {
                                Text(
                                    ComponentLog.rawLine(
                                        entry,
                                        state.names[entry.source],
                                        ZoneId.systemDefault(),
                                    ),
                                    color = Color(FactoryStyle.TEXT),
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
