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
        if (prompt.instructions.isNotEmpty()) {
            add(disclosureText())
            if (open) addAll(TranscriptRichTextProjection.textBlocks(prompt.factoryCode))
        }
        if (prompt.markdown) addAll(TranscriptRichTextProjection.textBlocks(prompt.body))
        else if (prompt.text.isNotEmpty()) add(prompt.literal)
        prompt.submitted?.let {
            addAll(it.files)
            it.delivery?.let { status ->
                if (status.actions.isNotEmpty()) add(context.getString(status.mode))
                if (status.error.isNotEmpty()) add(status.error)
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

    private fun disclosureText(): String =
        context.getString(
            if (prompt.factoryOrder) R.string.factory_full_request
            else R.string.prompt_additional_instructions
        )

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

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> {
        val blocks = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        fun plain(text: String, color: Int) {
            var end = text.length
            while (end > 0 && blocks.size < 3) {
                var start = end
                while (start > 0 && text[start - 1] != '\n' && text[start - 1] != '\r') start--
                val line = text.substring(start, end)
                if (!TextPolicy.blank(line))
                    blocks.addFirst(OpenCodeTranscript.PreviewLine(line, color, false))
                end = start - 1
            }
        }
        fun rich(content: List<RichTranscriptBlock>) {
            if (blocks.size >= 3) return
            for (line in TranscriptPreview.lines(content).asReversed()) {
                if (blocks.size >= 3) break
                blocks.addFirst(line)
            }
        }
        prompt.submitted?.let { content ->
            content.delivery?.let { state ->
                plain(state.error, FactoryStyle.RED)
                if (state.actions.isNotEmpty())
                    plain(context.getString(state.mode), FactoryStyle.MUTED)
            }
            for (file in content.files.asReversed()) {
                if (blocks.size >= 3) break
                plain(file, FactoryStyle.MUTED)
            }
        }
        if (prompt.markdown) rich(prompt.body) else plain(prompt.text, FactoryStyle.TEXT)
        if (prompt.instructions.isNotEmpty()) {
            if (open) rich(prompt.factoryCode)
            plain(disclosureText(), FactoryStyle.PETROL)
        }
        if (prompt.factoryOrder) plain(purposeText(), FactoryStyle.PETROL)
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
        if (prompt.instructions.isNotEmpty()) {
            val caption =
                stringResource(
                    if (prompt.factoryOrder) R.string.factory_full_request
                    else R.string.prompt_additional_instructions
                )
            TranscriptDisclosureScreen(
                TranscriptDisclosureState(
                    AnnotatedString(caption),
                    open,
                    true,
                    false,
                    null,
                    caption,
                ),
                toggle,
            )
            if (open)
                Column(Modifier.padding(start = 24.dp)) {
                    TranscriptRichText(prompt.factoryCode, fileDialog)
                }
        }
        if (prompt.text.isNotEmpty()) {
            if (prompt.markdown) {
                TranscriptRichText(prompt.body, fileDialog)
            } else PromptLiteral(prompt.literal, FactoryStyle.TEXT)
        }
        prompt.submitted?.let { SubmittedPromptScreen(it, preview, delivery) }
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
