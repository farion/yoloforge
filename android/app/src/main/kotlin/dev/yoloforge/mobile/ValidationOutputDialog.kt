package dev.yoloforge.mobile

import android.content.Context
import android.os.SystemClock
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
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
import org.json.JSONArray
import org.json.JSONObject

internal class ValidationRefreshGate(private var sampled: Long) {
    private var loading = false

    fun claim(online: Boolean, now: Long): Boolean {
        if (loading || !online || now - sampled < 3000) return false
        loading = true
        sampled = now
        return true
    }

    fun complete() {
        loading = false
    }
}

internal class ValidationOutputDialog(
    context: Context,
    run: JSONObject,
    private val online: () -> Boolean,
    private val reader: Reader,
) :
    OutputDialogWindow(
        context,
        "Integrationsvalidierung #" + run.optLong("integration"),
        "Validierungslog schließen",
        1100,
        true,
        12,
    ) {
    fun interface Reader {
        fun read(project: String, id: String): JSONArray
    }

    private val id = run.optString("id")
    private val project = run.optString("project")
    private val gate = ValidationRefreshGate(SystemClock.elapsedRealtime())
    private val reads = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val body = ValidationOutputBody(context)
    private var rendered = ""
    private var output = ""
    private var previousState = ""

    init {
        update(run)
    }

    fun refresh(data: JSONObject) {
        for (run in IntentFlow.records(data.optJSONArray("validations"))) if (
            id == run.optString("id")
        ) {
            update(run)
            return
        }
    }

    private fun update(run: JSONObject) {
        val status = run.optString("state")
        if (run.optString("log").isNotEmpty()) output = run.optString("log")
        val text =
            try {
                ProjectAutomation.details(JSONObject(run.toString()).put("log", output))
            } catch (_: Exception) {
                ProjectAutomation.details(run)
            }
        if (gate.claim(online(), SystemClock.elapsedRealtime())) {
            reads.launch {
                try {
                    val rows = runInterruptible(Dispatchers.IO) { reader.read(project, id) }
                    gate.complete()
                    if (isShowing)
                        for (detail in IntentFlow.records(rows)) if (id == detail.optString("id")) {
                            update(detail)
                            break
                        }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    gate.complete()
                }
            }
        }
        val follow =
            atEnd() && (status == "running" || previousState == ProjectAutomation.status("running"))
        previousState = ProjectAutomation.status(status)
        body.show(previousState, text, status == "running")
        if (rendered == text) return
        rendered = text
        replaceContent(body, follow)
    }

    override fun dismiss() {
        reads.cancel()
        super.dismiss()
    }
}

private data class ValidationOutputState(
    val status: String = "",
    val text: String = "",
    val running: Boolean = false,
)

private class ValidationOutputBody(context: Context) : AbstractComposeView(context) {
    private var state by mutableStateOf(ValidationOutputState())

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(status: String, text: String, running: Boolean) {
        state = ValidationOutputState(status, text, running)
    }

    @Composable
    override fun Content() {
        YoloTheme {
            Column {
                Text(state.status, color = Color(FactoryStyle.TEXT), fontSize = 14.sp)
                SelectionContainer {
                    Row(Modifier.padding(10.dp)) {
                        if (state.running) TranscriptDisclosureActivity()
                        Text(
                            state.text,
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
    }
}
