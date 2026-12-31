package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal sealed interface RichTranscriptBlock {
    data class Prose(val runs: List<TranscriptDocument.Inline>) : RichTranscriptBlock

    data class Code(val lines: List<TranscriptCodeLine>, val base: Int, val cell: Boolean) :
        RichTranscriptBlock

    data class TableRow(
        val cells: List<Pair<List<TranscriptDocument.Inline>, List<TranscriptDocument.Inline>>>
    ) : RichTranscriptBlock
}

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

    private val preview by lazy(LazyThreadSafetyMode.NONE) { TranscriptPreview.lines(blocks) }

    /** Overview previews do not depend on composition, attachment or implementation Views. */
    fun previewLines(): List<OpenCodeTranscript.PreviewLine> = preview

    /**
     * Text of the immutable rendered blocks, for native anchor lookup during the host migration.
     */
    fun textBlocks(): List<String> = TranscriptRichTextProjection.textBlocks(blocks)

    companion object {
        fun markdown(
            context: Context,
            body: String,
            fileDialog: ((String) -> Unit)?,
        ): TranscriptRichTextView {
            return TranscriptRichTextView(context).apply {
                this.blocks = TranscriptRichTextProjection.markdown(body)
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

internal object TranscriptRichTextProjection {
    fun textBlocks(blocks: List<RichTranscriptBlock>): List<String> =
        blocks.flatMap { block ->
            when (block) {
                is RichTranscriptBlock.Prose -> listOf(block.runs.joinToString("") { it.text })
                is RichTranscriptBlock.Code -> block.lines.map { it.text }
                is RichTranscriptBlock.TableRow ->
                    block.cells.map { (label, value) ->
                        label.joinToString("") { it.text } +
                            ": " +
                            value.joinToString("") { it.text }
                    }
            }
        }

    fun markdown(body: String): List<RichTranscriptBlock> =
        TranscriptMarkdown.parse(body).blocks.map {
            when (it) {
                is TranscriptDocument.Prose -> RichTranscriptBlock.Prose(it.lines)
                is TranscriptDocument.Code ->
                    RichTranscriptBlock.Code(
                        TranscriptCode.project(it.text, it.language, true),
                        FactoryStyle.TEXT,
                        true,
                    )
                is TranscriptDocument.TableRow -> RichTranscriptBlock.TableRow(it.cells)
            }
        }
}

@Composable
internal fun TranscriptRichText(
    blocks: List<RichTranscriptBlock>,
    fileDialog: ((String) -> Unit)? = null,
) {
    SelectionContainer {
        Column(Modifier.fillMaxWidth()) {
            for (block in blocks) {
                when (block) {
                    is RichTranscriptBlock.Prose -> TranscriptProse(block.runs, fileDialog)
                    is RichTranscriptBlock.Code -> TranscriptCodeBlock(block)
                    is RichTranscriptBlock.TableRow -> {
                        TranscriptBox(
                            "transcript-table-row",
                            Modifier.background(Color(FactoryStyle.CELL)),
                            8.dp,
                        ) {
                            for ((label, value) in block.cells) {
                                val runs =
                                    label.map { it.copy(strong = true) } +
                                        TranscriptDocument.Inline(": ") +
                                        value
                                TranscriptProse(runs, fileDialog)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun TranscriptProse(
    runs: List<TranscriptDocument.Inline>,
    fileDialog: ((String) -> Unit)?,
) {
    val uriHandler = LocalUriHandler.current
    val text =
        transcriptAnnotatedText(runs, fileDialog != null) { target ->
            if (TranscriptMarkdown.webTarget(target)) {
                try {
                    uriHandler.openUri(target)
                } catch (_: IllegalArgumentException) {
                    // Unsupported external intent: content remains visible and selectable.
                } catch (_: android.content.ActivityNotFoundException) {
                    // No installed URL handler, never fall back to executing another scheme.
                }
            } else fileDialog?.invoke(target)
        }
    if (fileDialog is MediaLinks && runs.any { it.target != null }) MediaLinkText(text, fileDialog)
    else TranscriptText(text, FactoryStyle.TEXT)
}

internal fun transcriptAnnotatedText(
    runs: List<TranscriptDocument.Inline>,
    localLinks: Boolean,
    onLink: (String) -> Unit,
): AnnotatedString {
    val text = AnnotatedString.Builder()
    for (run in runs) {
        val start = text.length
        text.append(run.text)
        val style =
            SpanStyle(
                color = Color(TranscriptTypography.color(run)),
                fontSize = TranscriptTypography.size(run).sp,
                fontWeight =
                    if (TranscriptTypography.strong(run)) FontWeight.Bold else FontWeight.Normal,
                fontStyle =
                    if (run.style == TranscriptDocument.Style.ITALIC) FontStyle.Italic
                    else FontStyle.Normal,
                background =
                    if (run.style == TranscriptDocument.Style.CODE)
                        Color(TranscriptTypography.CODE_BACKGROUND)
                    else Color.Unspecified,
            )
        if (text.length > start) {
            text.addStyle(style, start, text.length)
        }
        val target = run.target
        if (
            target != null &&
                text.length > start &&
                (TranscriptMarkdown.webTarget(target) || localLinks)
        ) {
            text.addLink(
                LinkAnnotation.Clickable(
                    target,
                    TextLinkStyles(
                        style =
                            SpanStyle(
                                color = Color(FactoryStyle.BLUE),
                                textDecoration = TextDecoration.Underline,
                            )
                    ),
                ) {
                    onLink(target)
                },
                start,
                text.length,
            )
        }
    }
    return text.toAnnotatedString()
}

@Composable
internal fun TranscriptCodeBlock(block: RichTranscriptBlock.Code) {
    val content: @Composable androidx.compose.foundation.layout.ColumnScope.() -> Unit = {
        for (line in block.lines) {
            val text = AnnotatedString.Builder(line.text)
            for (token in line.tokens) text.addStyle(
                SpanStyle(color = Color(codeColor(token.tone, block.base))),
                token.start,
                token.end,
            )
            val background =
                when (line.tone) {
                    TranscriptCodeLine.Tone.ADDED -> Color(0xff173329)
                    TranscriptCodeLine.Tone.REMOVED -> Color(0xff3b2429)
                    else -> Color.Transparent
                }
            TranscriptText(
                text.toAnnotatedString(),
                codeColor(line.tone, block.base),
                Modifier.fillMaxWidth().background(background),
            )
        }
    }
    if (block.cell)
        TranscriptBox(
            "transcript-code",
            Modifier.background(Color(FactoryStyle.CELL)),
            0.dp,
            content,
        )
    else Column(Modifier.fillMaxWidth(), content = content)
}

@Composable
internal fun TranscriptText(
    text: AnnotatedString,
    color: Int,
    modifier: Modifier = Modifier,
    layout: (androidx.compose.ui.text.TextLayoutResult) -> Unit = {},
) {
    Text(
        text,
        modifier,
        color = Color(color),
        onTextLayout = layout,
        style =
            TextStyle(
                fontSize = 14.sp,
                fontFamily = FontFamily.Monospace,
                platformStyle = PlatformTextStyle(includeFontPadding = false),
            ),
    )
}

internal fun codeColor(tone: TranscriptCodeLine.Tone, base: Int): Int =
    when (tone) {
        TranscriptCodeLine.Tone.BASE -> base
        TranscriptCodeLine.Tone.ADDED,
        TranscriptCodeLine.Tone.STRING -> FactoryStyle.GREEN
        TranscriptCodeLine.Tone.REMOVED -> FactoryStyle.RED
        TranscriptCodeLine.Tone.MUTED -> FactoryStyle.MUTED
        TranscriptCodeLine.Tone.NUMBER -> FactoryStyle.AMBER
        TranscriptCodeLine.Tone.KEYWORD -> FactoryStyle.BLUE
    }
