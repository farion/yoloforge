package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

sealed interface RichTranscriptBlock {
    data class Prose(val runs: List<TranscriptDocument.Inline>) : RichTranscriptBlock

    data class Code(val lines: List<TranscriptCodeLine>, val base: Int, val cell: Boolean) :
        RichTranscriptBlock

    data class TableRow(
        val cells: List<Pair<List<TranscriptDocument.Inline>, List<TranscriptDocument.Inline>>>
    ) : RichTranscriptBlock
}

object TranscriptRichTextProjection {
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
                        FactoryColors.TEXT,
                        true,
                    )
                is TranscriptDocument.TableRow -> RichTranscriptBlock.TableRow(it.cells)
            }
        }
}

@Composable
fun TranscriptRichTextContent(
    blocks: List<RichTranscriptBlock>,
    fileDialog: ((String) -> Unit)?,
    openWeb: (String) -> Unit,
    linkedText: (@Composable (AnnotatedString) -> Unit)?,
) {
    SelectionContainer {
        Column(Modifier.fillMaxWidth()) {
            for (block in blocks) {
                when (block) {
                    is RichTranscriptBlock.Prose ->
                        TranscriptProse(block.runs, fileDialog, openWeb, linkedText)
                    is RichTranscriptBlock.Code -> TranscriptCodeBlock(block)
                    is RichTranscriptBlock.TableRow -> {
                        TranscriptBox(
                            "transcript-table-row",
                            Modifier.background(Color(FactoryColors.CELL)),
                            8.dp,
                        ) {
                            for ((label, value) in block.cells) {
                                val runs =
                                    label.map { it.copy(strong = true) } +
                                        TranscriptDocument.Inline(": ") +
                                        value
                                TranscriptProse(runs, fileDialog, openWeb, linkedText)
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
    openWeb: (String) -> Unit,
    linkedText: (@Composable (AnnotatedString) -> Unit)?,
) {
    val text =
        transcriptAnnotatedText(runs, fileDialog != null) { target ->
            if (TranscriptMarkdown.webTarget(target)) openWeb(target)
            else fileDialog?.invoke(target)
        }
    if (linkedText != null && runs.any { it.target != null }) linkedText(text)
    else TranscriptText(text, FactoryColors.TEXT)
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
                                color = Color(FactoryColors.BLUE),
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
fun TranscriptCodeBlock(block: RichTranscriptBlock.Code) {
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
            Modifier.background(Color(FactoryColors.CELL)),
            0.dp,
            content,
        )
    else Column(Modifier.fillMaxWidth(), content = content)
}

@Composable
fun TranscriptText(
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
        style = TranscriptTypography.body,
    )
}

fun codeColor(tone: TranscriptCodeLine.Tone, base: Int): Int =
    when (tone) {
        TranscriptCodeLine.Tone.BASE -> base
        TranscriptCodeLine.Tone.ADDED,
        TranscriptCodeLine.Tone.STRING -> FactoryColors.GREEN
        TranscriptCodeLine.Tone.REMOVED -> FactoryColors.RED
        TranscriptCodeLine.Tone.MUTED -> FactoryColors.MUTED
        TranscriptCodeLine.Tone.NUMBER -> FactoryColors.AMBER
        TranscriptCodeLine.Tone.KEYWORD -> FactoryColors.BLUE
    }
