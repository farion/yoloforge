package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Rect
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.core.view.OneShotPreDrawListener
import androidx.core.view.isEmpty

/**
 * Only placement and lazy native-child ownership remain here; the disclosure control is Compose.
 */
internal class TranscriptDisclosure(
    context: Context,
    caption: CharSequence,
    factory: Boolean,
    key: String,
    group: List<OpenCodeTranscript.Activity>?,
    saved: MutableSet<String>,
    result: Int?,
    middleEllipsis: Boolean,
    private val expandedChanged: (() -> Unit)? = null,
    private val fill: (LinearLayout) -> Unit,
) : LinearLayout(context) {
    constructor(
        context: Context
    ) : this(context, "", false, "", null, mutableSetOf(), null, false, fill = {})

    private val activities = group?.toList()
    private val expansion =
        TranscriptDisclosureExpansion(
            saved,
            activities?.map { "activity/${it.key}" } ?: listOf(key),
        )
    private val details = LinearLayout(context).apply { orientation = VERTICAL }
    private val header: TranscriptDisclosureView

    init {
        orientation = VERTICAL
        val tooltip =
            activities?.take(8)?.joinToString(" · ") { activity ->
                val command = activity.command
                val text =
                    if (!TextPolicy.blank(command)) command.substringBefore('\n')
                    else
                        activity.value.optString(
                            "tool",
                            activity.value.optString("name", "Anweisung"),
                        )
                text.take(100)
            } ?: caption.toString()
        val styled = buildAnnotatedString {
            append(caption.toString())
            if (caption is Spanned) {
                for (span in caption.getSpans(0, caption.length, ForegroundColorSpan::class.java)) {
                    addStyle(
                        SpanStyle(color = Color(span.foregroundColor)),
                        caption.getSpanStart(span),
                        caption.getSpanEnd(span),
                    )
                }
            }
        }
        header =
            TranscriptDisclosureView(
                context,
                TranscriptDisclosureState(
                    styled,
                    expansion.open,
                    factory,
                    activities?.any { it.running() } == true,
                    result,
                    tooltip,
                    middleEllipsis,
                    activityGroup = activities != null,
                ),
                ::toggle,
            )
        addView(header, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        if (factory) details.setPaddingRelative(FactoryStyle.dp(context, 24), 0, 0, 0)
        if (expansion.open && expandedChanged == null) fill(details)
        details.visibility = if (expansion.open) View.VISIBLE else View.GONE
        addView(details)
        if (expandedChanged == null)
            activities
                ?.mapNotNull { it.turn() }
                ?.distinct()
                ?.forEach { turn ->
                    turn.onComplete {
                        header.update(
                            header.state.copy(active = activities.any { it.running() } == true)
                        )
                    }
                }
    }

    fun state(): TranscriptDisclosureState = header.state

    fun containsAnchor(key: Any): Boolean = activities?.any { "activity/${it.key}" == key } == true

    fun toggle() {
        val open = !expansion.open
        if (open && details.isEmpty() && expandedChanged == null) fill(details)
        expansion.toggle()
        details.visibility = if (open) View.VISIBLE else View.GONE
        header.update(
            header.state.copy(open = open, active = activities?.any { it.running() } == true)
        )
        if (expandedChanged != null) expandedChanged.invoke()
        else if (open && activities != null) revealActivityEnd(details)
    }

    private fun revealActivityEnd(details: View) {
        var parent = details.parent
        while (parent != null && parent !is ScrollView) parent = parent.parent
        val scroll = parent ?: return
        if (scroll is ConversationViewport.TranscriptScroll) scroll.pauseFollowing()
        OneShotPreDrawListener.add(details) {
            if (details.visibility != View.VISIBLE) return@add
            val end = Rect(0, details.height, 0, details.height)
            scroll.offsetDescendantRectToMyCoords(details, end)
            val overflow = end.bottom - (scroll.scrollY + scroll.height - scroll.paddingBottom)
            if (overflow > 0) scroll.scrollBy(0, overflow)
        }
    }
}
