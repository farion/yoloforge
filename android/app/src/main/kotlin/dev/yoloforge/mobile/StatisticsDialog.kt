package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible

/** Prepared-data-only reader, refreshed by the existing foreground event feed. */
internal class StatisticsDialog(
    context: Context,
    kind: String,
    private val id: String,
    private val api: Api,
) : OutputDialogWindow(context, "Statistik", "Schließen", 720) {
    private val path = "/v1/${if (kind == "intent") "tickets" else "directs"}/$id/statistics"
    private val reads = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var result by mutableStateOf<StatisticsData?>(null)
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
                setContent {
                    YoloTheme {
                        StatisticsScreen(
                            result,
                            failure,
                            expanded,
                            stringResource(R.string.statistics_details_expanded),
                            stringResource(R.string.statistics_details_collapsed),
                            { stringResource(R.string.statistics_section_details, it) },
                            { SkeletonScreen(SkeletonKind.ROWS) },
                        ) { key ->
                            expanded = if (key in expanded) expanded - key else expanded + key
                        }
                    }
                }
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
                val next = runInterruptible(Dispatchers.IO) { api.statistics(path) }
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
}
