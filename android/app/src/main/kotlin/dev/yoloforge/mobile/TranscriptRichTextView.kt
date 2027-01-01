package dev.yoloforge.mobile

import android.content.Context
import android.util.LruCache
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.ViewCompositionStrategy

/** A native host only: all text, links, tables, syntax and diff rows are rendered by Compose. */
internal class TranscriptRichTextView(context: Context) : AbstractComposeView(context) {
    private var blocks: List<RichTranscriptBlock> = emptyList()
    private var fileDialog: ((String) -> Unit)? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        YoloTheme { TranscriptRichText(blocks, fileDialog) }
    }

    private val preview by lazy(LazyThreadSafetyMode.NONE) { TranscriptPreview.lines(blocks, 10) }

    /** Overview previews do not depend on composition, attachment or implementation Views. */
    fun previewLines(limit: Int = 3): List<OpenCodeTranscript.PreviewLine> = preview.takeLast(limit)

    /**
     * Text of the immutable rendered blocks, for native anchor lookup during the host migration.
     */
    fun textBlocks(): List<String> = TranscriptRichTextProjection.textBlocks(blocks)

    companion object {
        // Parsed blocks contain only immutable presentation data, not Views or callbacks.
        private val markdownBlocks =
            object : LruCache<String, List<RichTranscriptBlock>>(1024 * 1024) {
                override fun sizeOf(key: String, value: List<RichTranscriptBlock>): Int =
                    key.length + 256
            }

        fun markdown(
            context: Context,
            body: String,
            fileDialog: ((String) -> Unit)?,
        ): TranscriptRichTextView {
            return TranscriptRichTextView(context).apply {
                this.blocks =
                    markdownBlocks.get(body)
                        ?: TranscriptRichTextProjection.markdown(body).also {
                            markdownBlocks.put(body, it)
                        }
                this.fileDialog = fileDialog
            }
        }

        fun code(
            context: Context,
            body: String,
            base: Int,
            highlight: Boolean,
            language: String,
            cell: Boolean = false,
        ): TranscriptRichTextView =
            TranscriptRichTextView(context).apply {
                blocks =
                    listOf(
                        RichTranscriptBlock.Code(
                            TranscriptCode.project(body, language, highlight),
                            base,
                            cell,
                        )
                    )
            }
    }
}

@Composable
internal fun TranscriptRichText(
    blocks: List<RichTranscriptBlock>,
    fileDialog: ((String) -> Unit)? = null,
) {
    val uriHandler = LocalUriHandler.current
    TranscriptRichTextContent(
        blocks,
        fileDialog,
        openWeb = { target ->
            try {
                uriHandler.openUri(target)
            } catch (_: IllegalArgumentException) {
                // Unsupported external intent: content remains visible and selectable.
            } catch (_: android.content.ActivityNotFoundException) {
                // No installed URL handler, never fall back to executing another scheme.
            }
        },
        linkedText =
            if (fileDialog is MediaLinks) { text -> MediaLinkText(text, fileDialog) } else null,
    )
}
