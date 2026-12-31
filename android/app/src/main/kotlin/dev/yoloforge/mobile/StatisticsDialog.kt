package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import org.json.JSONObject

/** Prepared-data-only reader, refreshed by the existing foreground event feed. */
internal class StatisticsDialog(
    context: Context,
    kind: String,
    private val id: String,
    private val api: Api,
) : OutputDialogWindow(context, "Statistik", "Schließen", 720) {
    private val path = "/v1/${if (kind == "intent") "tickets" else "directs"}/$id/statistics"
    private val reads = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var result by mutableStateOf<JSONObject?>(null)
    private var failure by mutableStateOf<String?>(null)
    private var expanded by mutableStateOf<Set<String>>(emptySet())
    private var loading = false
    private var dirty = false

    init {
        replaceContent(
            ComposeView(context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent { YoloTheme { Content() } }
            },
            false,
        )
        setOnDismissListener { reads.cancel() }
        show()
        refresh()
    }

    fun changed(scope: String) {
        if (!isShowing || scope.isNotEmpty() && scope != id) return
        if (loading) dirty = true else refresh()
    }

    fun close() {
        dismiss()
    }

    private fun refresh() {
        if (!isShowing) return
        loading = true
        reads.launch {
            try {
                val next = runInterruptible(Dispatchers.IO) { api.request("GET", path, null) }
                if (isShowing) {
                    result = next
                    failure = null
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                if (isShowing) failure = error.message ?: error.javaClass.simpleName
            } finally {
                loading = false
                if (dirty) {
                    dirty = false
                    refresh()
                }
            }
        }
    }

    @Composable
    private fun Content() {
        SelectionContainer {
            Column {
                Text(
                    "Nur gemessene Werte. Fehlende Messwerte sind keine Nullwerte.",
                    color = Color(FactoryStyle.TEXT),
                )
                Text(
                    "Beobachtete Anfragedauer ist keine Modellrechenzeit. Gemeldete Kosten sind keine Rechnung.",
                    color = Color(FactoryStyle.TEXT),
                )
                failure?.let { Text(it, color = Color(FactoryStyle.RED)) }
                if (result == null && failure == null) {
                    Box(Modifier.fillMaxWidth().height(240.dp)) {
                        SkeletonScreen(ContentSkeleton.Kind.ROWS)
                    }
                }
                val rows = result?.optJSONArray("rows")
                if (result != null)
                    for (section in StatisticsData.SECTIONS) {
                        Text(
                            section[1],
                            Modifier.padding(top = 16.dp, bottom = 8.dp),
                            color = Color(FactoryStyle.TEXT),
                            fontSize = 17.sp,
                        )
                        Metric(section[2], StatisticsData.find(rows, section[0], section[2]))
                        val open = section[0] in expanded
                        val description =
                            stringResource(R.string.statistics_section_details, section[1])
                        TextButton(
                            onClick = {
                                expanded =
                                    if (open) expanded - section[0] else expanded + section[0]
                            },
                            modifier = Modifier.semantics { contentDescription = description },
                        ) {
                            Text(
                                stringResource(
                                    if (open) R.string.statistics_details_expanded
                                    else R.string.statistics_details_collapsed
                                )
                            )
                        }
                        if (open) {
                            for (metric in StatisticsData.metrics(section[0])) {
                                if (metric != section[2])
                                    Metric(metric, StatisticsData.find(rows, section[0], metric))
                            }
                            if (rows != null)
                                for (i in 0 until rows.length()) {
                                    val row = rows.optJSONObject(i) ?: continue
                                    if (
                                        row.optString("section") != section[0] ||
                                            row.optString("dimension").isEmpty()
                                    )
                                        continue
                                    Text(
                                        StatisticsData.dimension(row.optString("dimension")),
                                        color = Color(FactoryStyle.TEXT),
                                        fontSize = 12.sp,
                                    )
                                    Metric(row.optString("metric"), row)
                                }
                        }
                    }
            }
        }
    }

    @Composable
    private fun Metric(metric: String, record: JSONObject?) {
        Row(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
            Text(
                StatisticsData.label(metric),
                Modifier.weight(1f),
                color = Color(FactoryStyle.TEXT),
                fontSize = 14.sp,
            )
            Text(StatisticsData.value(record), color = Color(FactoryStyle.TEXT), fontSize = 14.sp)
        }
    }
}
