package dev.yoloforge.mobile

import android.content.Context
import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import org.json.JSONObject

internal object ReleaseLogProjection {
    fun project(
        data: JSONObject?,
        summary: JSONObject?,
        online: Boolean,
        failed: Boolean,
        loading: Boolean,
        runner: (String) -> String,
        date: (Long) -> String,
    ): ReleaseLogUi {
        val run = if (data == null) summary else data.optJSONObject("release")
        val details = ArrayList<String>()
        if (run != null) {
            details.add(date(run.optLong("started_unix_ms")))
            details.add("Runner: " + runner(run.optString("runner")))
            ProjectRelease.duration(run)?.let { details.add(it) }
            if (!run.isNull("checkout_commit"))
                details.add("Ausgangscommit: " + run.optString("checkout_commit"))
            if (run.optBoolean("checkout_dirty"))
                details.add("Der Checkout enthielt lokale Änderungen.")
            run.optJSONObject("attributes")?.let { values ->
                values.keys().forEach { details.add(it + ": " + values.optString(it)) }
            }
        }
        val status = run?.let { ProjectRelease.status(it) }
        val output = if (data == null) null else IntentFlow.field(data, "log")
        return ReleaseLogUi(
            run?.let { ProjectRelease.title(it) } ?: "Release",
            status,
            status?.let { pillColor(it) } ?: FactoryStyle.MUTED,
            details,
            run?.let { "Skriptversion: " + it.optString("script") },
            run?.optString("status") == "running",
            online && run?.optString("status") == "running" && !run.optBoolean("cancel_requested"),
            run?.optString("status") == "failed" &&
                output?.contains("Runner connection lost.") == true,
            !online,
            online && failed,
            online && !failed && loading && data == null,
            output,
        )
    }
}

internal class ReleaseOutputDialog(
    context: Context,
    project: String,
    id: String,
    private val summary: JSONObject?,
    private val cache: MutableMap<String, JSONObject>,
    private val client: Client,
    private val online: () -> Boolean,
    private val host: Host,
) :
    OutputDialogWindow(
        context,
        "Release",
        "Release-Log schließen",
        null,
        true,
        12,
        fullScreen = true,
    ) {
    fun interface Client {
        fun get(): Api
    }

    interface Host {
        fun runnerName(id: String): String

        fun date(unixMs: Long): String

        fun cancel(path: String)
    }

    val path = "/v1/projects/$project/releases/$id"
    var data: JSONObject? = null
    private val reads = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val body = ReleaseOutputBody(context) { host.cancel(path) }
    var loading = false
        private set

    var failed = false
        private set

    init {
        refreshAction("Release aktualisieren", { load() })
    }

    fun running(): Boolean =
        IntentFlow.field(IntentFlow.child(data, "release"), "status") == "running"

    fun observe(observed: JSONObject) {
        failed = false
        render(observed)
    }

    fun load() {
        if (loading) return
        try {
            val api = client.get()
            val key = api.base + path
            loading = online()
            failed = false
            render(cache[key])
            if (!online()) return
            reads.launch {
                val fresh =
                    try {
                        runInterruptible(Dispatchers.IO) { api.request("GET", path, null) }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (error: Exception) {
                        Log.d("YoloForge", "Release log unavailable", error)
                        null
                    }
                if (!isShowing) return@launch
                loading = false
                failed = fresh == null
                if (fresh != null) cache[key] = fresh
                render(fresh ?: data)
            }
        } catch (_: Exception) {
            loading = false
            failed = true
            render(data)
        }
    }

    fun render(observed: JSONObject?) {
        data = observed
        val state =
            ReleaseLogProjection.project(
                data,
                summary,
                online(),
                failed,
                loading,
                host::runnerName,
                host::date,
            )
        heading(state.title)
        if (!body.show(state)) return
        replaceContent(body, false)
    }

    override fun dismiss() {
        reads.cancel()
        super.dismiss()
    }
}

private class ReleaseOutputBody(context: Context, private val cancel: () -> Unit) :
    AbstractComposeView(context) {
    constructor(context: Context) : this(context, {})

    private var state by mutableStateOf<ReleaseLogUi?>(null)

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(next: ReleaseLogUi): Boolean {
        if (state == next) return false
        state = next
        return true
    }

    @Composable
    override fun Content() {
        val current = state ?: return
        YoloTheme {
            val icon =
                current.status?.let {
                    statusPillIcon(FactoryStyle.labeledStatusIcon(it, current.color))?.painter
                }
            ReleaseOutputScreen(current, AndroidTranscriptPlatform, icon, cancel)
        }
    }
}
