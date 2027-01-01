package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** One tagged scroll-anchor boundary. The whole prompt, including attachments, is Compose. */
internal class TranscriptPromptView(
    context: Context,
    private val prompt: TranscriptPromptUi,
    key: String,
    saved: MutableSet<String>,
    private val fileDialog: ((String) -> Unit)?,
    private val preview: ((Int) -> Unit)?,
    private val delivery: ((String) -> Unit)?,
) : AbstractComposeView(context) {
    constructor(
        context: Context
    ) : this(
        context,
        TranscriptPromptUi.create("", "", false, FactoryStyle.BLUE, null),
        "",
        mutableSetOf(),
        null,
        null,
        null,
    )

    private val expansion = TranscriptDisclosureExpansion(saved, listOf(key))
    private var open by mutableStateOf(expansion.open)

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun state(): TranscriptPromptUi = prompt

    fun factoryOpen(): Boolean = open

    fun textBlocks(): List<String> = buildList {
        if (prompt.factoryOrder) add(purposeText())
        if (prompt.rework == null) addAll(disclosureBlocks())
        if (prompt.markdown) addAll(TranscriptRichTextProjection.textBlocks(prompt.body))
        else if (prompt.text.isNotEmpty()) add(prompt.literal)
        prompt.rework?.let {
            if (it.context.isNotEmpty()) {
                add(context.getString(R.string.rework_context))
                addAll(
                    it.context.map { line ->
                        if (line.label == 0) line.text else context.getString(line.label)
                    }
                )
            }
            addAll(disclosureBlocks())
        }
        prompt.submitted?.let {
            addAll(it.files)
            it.delivery?.let { status ->
                if (status.actions.isNotEmpty()) add(context.getString(status.mode))
                if (status.error.isNotEmpty()) add(status.error)
            }
        }
    }

    private fun disclosureBlocks(): List<String> = buildList {
        if (prompt.instructions.isNotEmpty()) {
            add(context.getString(prompt.disclosureLabel))
            if (open) {
                if (prompt.rework != null) add(prompt.instructions)
                else addAll(TranscriptRichTextProjection.textBlocks(prompt.factoryCode))
            }
        }
    }

    private fun purposeText(): String =
        if (prompt.purpose != 0) context.getString(prompt.purpose)
        else
            (prompt.instructions.ifEmpty { prompt.text })
                .lineSequence()
                .firstOrNull { it.isNotBlank() }
                .orEmpty()

    @Composable
    override fun Content() {
        YoloTheme {
            TranscriptPromptScreen(
                prompt,
                open,
                { open = expansion.toggle() },
                fileDialog,
                { preview?.invoke(it) },
                { delivery?.invoke(it) },
            )
        }
    }

    fun previewLines(limit: Int = 3): List<OpenCodeTranscript.PreviewLine> {
        val blocks = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        fun rich(content: List<RichTranscriptBlock>) {
            if (blocks.size >= limit) return
            for (line in TranscriptPreview.lines(content, limit).asReversed()) {
                if (blocks.size >= limit) break
                blocks.addFirst(line)
            }
        }
        prompt.submitted?.let { content ->
            content.delivery?.let { state ->
                blocks.prependPreview(state.error, FactoryStyle.RED, limit = limit)
                if (state.actions.isNotEmpty())
                    blocks.prependPreview(
                        context.getString(state.mode),
                        FactoryStyle.MUTED,
                        limit = limit,
                    )
            }
            for (file in content.files.asReversed()) {
                if (blocks.size >= limit) break
                blocks.prependPreview(file, FactoryStyle.MUTED, limit = limit)
            }
        }
        if (prompt.markdown) rich(prompt.body)
        else blocks.prependPreview(prompt.text, FactoryStyle.TEXT, limit = limit)
        if (prompt.instructions.isNotEmpty()) {
            if (open) rich(prompt.factoryCode)
            blocks.prependPreview(
                context.getString(prompt.disclosureLabel),
                FactoryStyle.PETROL,
                limit = limit,
            )
        }
        if (prompt.factoryOrder)
            blocks.prependPreview(purposeText(), FactoryStyle.PETROL, limit = limit)
        return blocks.toList()
    }
}

@Composable
internal fun TranscriptPromptScreen(
    prompt: TranscriptPromptUi,
    open: Boolean,
    toggle: () -> Unit,
    fileDialog: ((String) -> Unit)?,
    preview: (Int) -> Unit,
    delivery: (String) -> Unit,
) {
    TranscriptBox(
        "transcript-prompt",
        Modifier.background(Color(prompt.background))
            .drawBehind { drawRect(Color(prompt.marker), size = Size(6.dp.toPx(), size.height)) }
            .padding(start = 6.dp),
        12.dp,
    ) {
        if (prompt.factoryOrder)
            PromptLiteral(
                if (prompt.purpose != 0) stringResource(prompt.purpose)
                else
                    (prompt.instructions.ifEmpty { prompt.text })
                        .lineSequence()
                        .firstOrNull { it.isNotBlank() }
                        .orEmpty(),
                FactoryStyle.PETROL,
            )
        if (prompt.rework == null) PromptFactoryDetails(prompt, open, toggle, fileDialog)
        if (prompt.text.isNotEmpty()) {
            if (prompt.markdown) {
                TranscriptRichText(prompt.body, fileDialog)
            } else PromptLiteral(prompt.literal, FactoryStyle.TEXT)
        }
        prompt.rework?.let { rework ->
            if (rework.context.isNotEmpty()) {
                PromptLiteral(stringResource(R.string.rework_context), FactoryStyle.TEXT)
                for (line in rework.context) {
                    Column(Modifier.padding(start = (line.depth.coerceAtMost(5) * 12).dp)) {
                        PromptLiteral(
                            if (line.label == 0) line.text else stringResource(line.label),
                            if (line.heading) FactoryStyle.MUTED else FactoryStyle.TEXT,
                        )
                    }
                }
            }
            PromptFactoryDetails(prompt, open, toggle, fileDialog)
        }
        prompt.submitted?.let { SubmittedPromptScreen(it, preview, delivery) }
    }
}

@Composable
private fun PromptFactoryDetails(
    prompt: TranscriptPromptUi,
    open: Boolean,
    toggle: () -> Unit,
    fileDialog: ((String) -> Unit)?,
) {
    if (prompt.instructions.isEmpty()) return
    val caption = stringResource(prompt.disclosureLabel)
    TranscriptDisclosureScreen(
        AndroidTranscriptPlatform,
        TranscriptDisclosureState(AnnotatedString(caption), open, true, false, null, caption),
        toggle,
    )
    if (open)
        Column(Modifier.padding(start = 24.dp)) {
            if (prompt.rework != null) PromptLiteral(prompt.instructions, FactoryStyle.TEXT)
            else TranscriptRichText(prompt.factoryCode, fileDialog)
        }
}

@Composable
private fun PromptLiteral(text: String, color: Int) {
    SelectionContainer {
        Text(
            text,
            color = Color(color),
            style =
                TextStyle(
                    fontFamily = FontFamily.Monospace,
                    fontSize = 14.sp,
                    platformStyle = PlatformTextStyle(includeFontPadding = false),
                ),
        )
    }
}
