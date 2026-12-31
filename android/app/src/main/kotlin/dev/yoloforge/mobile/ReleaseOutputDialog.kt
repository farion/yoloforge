package dev.yoloforge.mobile

import android.content.Context
import android.util.Log
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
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

internal data class ReleaseLogUi(
    val title: String,
    val status: String?,
    val color: Int,
    val details: List<String>,
    val script: String?,
    val running: Boolean,
    val cancel: Boolean,
    val connectionLost: Boolean,
    val offline: Boolean,
    val failed: Boolean,
    val loading: Boolean,
    val log: String?,
)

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
            status?.let { IntentFlow.pillColor(it) } ?: FactoryStyle.MUTED,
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
        state?.let { YoloTheme { ReleaseOutputScreen(it, cancel) } }
    }
}

@Composable
internal fun ReleaseOutputScreen(state: ReleaseLogUi, cancel: () -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        state.status?.let {
            Row(
                Modifier.background(
                        Color(FactoryStyle.pillFill(state.color)),
                        RoundedCornerShape(6.dp),
                    )
                    .padding(horizontal = 9.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                val icon = FactoryStyle.labeledStatusIcon(it, state.color)
                if (icon != 0)
                    Icon(painterResource(icon), null, Modifier.size(12.dp), tint = Color.White)
                Text(it, color = Color.White, fontSize = 12.sp)
            }
        }
        state.details.take(2).forEach { ReleaseDetail(it) }
        state.script?.let {
            Row {
                if (state.running) TranscriptDisclosureActivity()
                ReleaseDetail(it)
            }
        }
        state.details.drop(2).forEach { ReleaseDetail(it) }
        if (state.cancel) TextButton(onClick = cancel) { Text("Release abbrechen") }
        if (state.connectionLost)
            ReleaseDetail("Runner nicht erreichbar. Das Skript kann noch laufen.")
        Text("Release-Log", color = Color(FactoryStyle.MUTED), fontSize = 13.sp)
        if (state.offline) ReleaseDetail("Keine Verbindung zur Factory.")
        else if (state.failed) ReleaseDetail("Release-Log konnte nicht geladen werden.")
        else if (state.loading)
            Canvas(Modifier.fillMaxWidth().height(144.dp)) {
                repeat(5) { line ->
                    drawRect(
                        Color(FactoryStyle.CELL),
                        Offset(0f, line * 26.dp.toPx()),
                        Size(size.width * if (line % 2 == 0) .85f else .65f, 14.dp.toPx()),
                    )
                }
            }
        state.log?.let {
            SelectionContainer {
                Text(
                    it,
                    color = Color(FactoryStyle.TEXT),
                    style =
                        TextStyle(
                            fontFamily = FontFamily.Monospace,
                            fontSize = 14.sp,
                            platformStyle = PlatformTextStyle(includeFontPadding = false),
                        ),
                )
            }
        }
    }
}

@Composable
private fun ReleaseDetail(text: String) {
    SelectionContainer { Text(text, color = Color(FactoryStyle.TEXT), fontSize = 15.sp) }
}
