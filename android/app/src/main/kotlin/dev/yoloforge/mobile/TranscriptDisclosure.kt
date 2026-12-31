package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Rect
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.core.view.OneShotPreDrawListener
import androidx.core.view.isEmpty

internal data class TranscriptDisclosureState(
    val caption: AnnotatedString,
    val open: Boolean,
    val factory: Boolean,
    val active: Boolean,
    val result: Int?,
    val tooltip: String,
    val middleEllipsis: Boolean = false,
    val activityGroup: Boolean = false,
) {
    val color: Int
        get() = if (factory) FactoryStyle.PETROL else FactoryStyle.MUTED

    val working: Boolean
        get() = if (activityGroup) active else result?.let { it == 0 } ?: active

    val icon: Int
        get() =
            when {
                activityGroup -> if (open) R.drawable.ic_minus else R.drawable.ic_plus
                result == 2 -> R.drawable.ic_clock
                result != null && result > 0 -> R.drawable.ic_check_circle
                result != null && result < 0 -> R.drawable.ic_x
                open -> R.drawable.ic_minus
                else -> R.drawable.ic_plus
            }

    val iconColor: Int
        get() =
            when {
                activityGroup -> color
                result == 2 -> FactoryStyle.AMBER
                result != null && result > 0 -> FactoryStyle.GREEN
                result != null && result < 0 -> FactoryStyle.RED
                else -> color
            }

    val statusDescription: String
        get() =
            when {
                working -> "arbeitet"
                activityGroup -> if (open) "ausgeklappt" else "eingeklappt"
                result == 2 -> "wartet"
                result != null && result > 0 -> "abgeschlossen"
                result != null && result < 0 -> "fehlgeschlagen"
                open -> "ausgeklappt"
                else -> "eingeklappt"
            }

    fun description(): String = caption.text + if (open) " · einklappen" else " · ausklappen"
}

/** Expansion policy is independent of widgets and uses the existing per-activity stable keys. */
internal class TranscriptDisclosureExpansion(
    private val saved: MutableSet<String>,
    private val keys: List<String>,
) {
    var open: Boolean = keys.any { it in saved }
        private set

    init {
        if (open) saved.addAll(keys)
    }

    fun toggle(): Boolean {
        open = !open
        if (open) saved.addAll(keys) else saved.removeAll(keys.toSet())
        return open
    }
}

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
    private val fill: (LinearLayout) -> Unit,
) : LinearLayout(context) {
    constructor(
        context: Context
    ) : this(context, "", false, "", null, mutableSetOf(), null, false, {})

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
        if (expansion.open) fill(details)
        details.visibility = if (expansion.open) View.VISIBLE else View.GONE
        addView(details)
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
        if (open && details.isEmpty()) fill(details)
        expansion.toggle()
        details.visibility = if (open) View.VISIBLE else View.GONE
        header.update(
            header.state.copy(open = open, active = activities?.any { it.running() } == true)
        )
        if (open && activities != null) revealActivityEnd(details)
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
