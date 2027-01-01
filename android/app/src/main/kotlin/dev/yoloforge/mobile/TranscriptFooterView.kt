package dev.yoloforge.mobile

import android.content.Context
import android.text.SpannableString
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ImageSpan
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal data class FooterSlot(var content: TranscriptFooter) {
    var view: TranscriptFooterView? = null

    fun append(text: String) {
        content = content.append(text)
        view?.show(content)
    }

    fun markOutcome(outcome: String?) {
        content = content.mark(outcome)
        view?.show(content)
    }
}

/** Temporary placement boundary; the footer itself is rendered and updated by Compose. */
internal class TranscriptFooterView @JvmOverloads constructor(context: Context, text: String = "") :
    AbstractComposeView(context) {
    private var footer by mutableStateOf(TranscriptFooter(text))

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun append(text: String) {
        footer = footer.append(text)
    }

    fun markOutcome(outcome: String?) {
        footer = footer.mark(outcome)
    }

    fun state(): TranscriptFooter = footer

    fun show(content: TranscriptFooter) {
        footer = content
    }

    @Composable
    override fun Content() {
        YoloTheme { TranscriptFooterScreen(footer) }
    }

    /** Existing overview cards still consume styled native excerpts, not a second composition. */
    fun previewText(): CharSequence =
        SpannableStringBuilder().apply {
            for (part in footer.parts) when (part) {
                is TranscriptFooterPart.Text -> append(part.text)
                is TranscriptFooterPart.Outcome -> {
                    val drawable = requireNotNull(context.getDrawable(part.outcome.icon)).mutate()
                    drawable.setTint(part.outcome.color)
                    drawable.setBounds(
                        0,
                        0,
                        FactoryStyle.dp(context, 16),
                        FactoryStyle.dp(context, 16),
                    )
                    val status =
                        SpannableString(
                            if (isEmpty()) context.getString(part.outcome.label) + "  \uFFFC"
                            else "  \uFFFC"
                        )
                    status.setSpan(
                        ImageSpan(drawable, ImageSpan.ALIGN_BASELINE),
                        status.length - 1,
                        status.length,
                        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                    )
                    append(status)
                }
            }
        }

    fun previewLines(limit: Int = 3): List<OpenCodeTranscript.PreviewLine> {
        val text = previewText()
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        result.prependPreview(text, FactoryStyle.MUTED, limit = limit)
        return result.toList()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TranscriptFooterScreen(footer: TranscriptFooter) {
    val iconSize = with(LocalDensity.current) { 16.dp.toSp() }
    val labels =
        footer.parts.filterIsInstance<TranscriptFooterPart.Outcome>().associate {
            it.outcome.label to stringResource(it.outcome.label)
        }
    val description = footer.description { requireNotNull(labels[it]) }
    val text = buildAnnotatedString {
        footer.parts.forEachIndexed { index, part ->
            when (part) {
                is TranscriptFooterPart.Text -> append(part.text)
                is TranscriptFooterPart.Outcome -> {
                    if (length == 0) append(labels.getValue(part.outcome.label))
                    append("\u00a0\u00a0")
                    appendInlineContent("outcome/$index", labels.getValue(part.outcome.label))
                }
            }
        }
    }
    val inline = buildMap {
        footer.parts.forEachIndexed { index, part ->
            if (part is TranscriptFooterPart.Outcome) {
                put(
                    "outcome/$index",
                    InlineTextContent(
                        Placeholder(iconSize, iconSize, PlaceholderVerticalAlign.AboveBaseline)
                    ) {
                        TooltipBox(
                            positionProvider =
                                TooltipDefaults.rememberTooltipPositionProvider(
                                    TooltipAnchorPosition.Above
                                ),
                            tooltip = {
                                PlainTooltip { Text(labels.getValue(part.outcome.label)) }
                            },
                            state = rememberTooltipState(),
                        ) {
                            Icon(
                                painterResource(part.outcome.icon),
                                null,
                                Modifier.size(16.dp),
                                tint = Color(part.outcome.color),
                            )
                        }
                    },
                )
            }
        }
    }
    SelectionContainer {
        Text(
            text,
            Modifier.semantics { contentDescription = description },
            inlineContent = inline,
            color = Color(FactoryStyle.MUTED),
            style =
                TextStyle(
                    fontFamily = FontFamily.Monospace,
                    fontSize = 14.sp,
                    platformStyle = PlatformTextStyle(includeFontPadding = false),
                ),
        )
    }
}
