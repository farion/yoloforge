package dev.yoloforge.mobile

import android.content.Context
import android.content.res.Resources
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource

internal class TranscriptNoticeView(context: Context) : AbstractComposeView(context) {
    private var notice: TranscriptNotice? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        val state = notice ?: return
        YoloTheme {
            TranscriptNoticeScreen(
                state = state.content(LocalResources.current),
                openLabel = stringResource(R.string.open_code_open_technical_details),
                dialogTitle = stringResource(R.string.open_code_technical_details),
                closeLabel = stringResource(R.string.open_code_close_technical_details),
            ) {
                TranscriptDiagnostics.fields(state.payload)
            }
        }
    }

    private fun TranscriptNotice.content(resources: Resources) =
        TranscriptNoticeContent(
            resources.getString(title, *titleArguments.toTypedArray()),
            if (interrupted) null
            else detail ?: resources.getString(R.string.open_code_execution_failed),
            color,
        )

    fun textBlocks(): List<String> = listOfNotNull(notice?.content(resources)?.summary)

    fun resolvedByModelOutput(): Boolean =
        (notice?.payload as? org.json.JSONObject)?.optString("message") != "Step interrupted"

    fun previewLines(limit: Int = 3): List<OpenCodeTranscript.PreviewLine> {
        val state = notice ?: return emptyList()
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        result.prependPreview(state.content(resources).summary, state.color, limit = limit)
        return result.toList()
    }

    companion object {
        fun create(context: Context, notice: TranscriptNotice): TranscriptNoticeView =
            TranscriptNoticeView(context).apply { this.notice = notice }
    }
}
