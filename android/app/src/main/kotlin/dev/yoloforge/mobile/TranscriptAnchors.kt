package dev.yoloforge.mobile

import android.view.View
import android.view.ViewGroup
import android.widget.ScrollView
import androidx.core.view.OneShotPreDrawListener

/** Pixel anchoring is isolated from data reads and is applied only after layout. */
internal object TranscriptAnchors {
    data class Anchor(val key: Any, val y: Int)

    fun capture(messages: ViewGroup, scroll: ScrollView): Anchor? {
        for (i in 0 until messages.childCount) {
            val child = messages.getChildAt(i)
            val y = relativeY(child, scroll)
            if (y + child.height > 0 && y < scroll.height) {
                (child as? ViewGroup)
                    ?.let { capture(it, scroll) }
                    ?.let {
                        return it
                    }
                child.tag?.let {
                    return Anchor(it, y)
                }
            }
        }
        return null
    }

    fun restore(
        messages: ViewGroup,
        scroll: ScrollView,
        anchor: Anchor,
        current: () -> Boolean,
        complete: (Boolean) -> Unit,
    ) {
        fun afterLayout() {
            OneShotPreDrawListener.add(scroll) {
                if (!current()) {
                    complete(false)
                } else if (pendingLayout(messages) || scroll.isLayoutRequested) {
                    // Compose can dispatch a native pre-draw before its AndroidView
                    // has measured a requested child layout. Do not consume the
                    // anchor against the previous layout.
                    afterLayout()
                } else {
                    val child = find(messages, anchor.key)
                    if (child != null) {
                        val delta = relativeY(child, scroll) - anchor.y
                        if (scroll is ConversationViewport.TranscriptScroll) {
                            scroll.restoreReadingPosition(delta)
                        } else scroll.scrollBy(0, delta)
                    }
                    complete(child != null)
                }
            }
            scroll.postInvalidateOnAnimation()
        }
        afterLayout()
    }

    private fun pendingLayout(view: View): Boolean =
        view.visibility != View.GONE &&
            (view.isLayoutRequested ||
                view is ViewGroup &&
                    (0 until view.childCount).any { pendingLayout(view.getChildAt(it)) })

    private fun find(parent: ViewGroup, key: Any): View? {
        parent.findViewWithTag<View>(key)?.let {
            return it
        }
        for (i in 0 until parent.childCount) {
            val child = parent.getChildAt(i)
            if (child is TranscriptDisclosure && child.containsAnchor(key)) return child
            if (child is ViewGroup)
                find(child, key)?.let {
                    return it
                }
        }
        return null
    }

    fun offset(scroll: ScrollView, y: Int, current: () -> Boolean, complete: () -> Unit) {
        OneShotPreDrawListener.add(scroll) {
            if (current()) {
                scroll.scrollTo(0, y)
                complete()
            }
        }
        scroll.invalidate()
    }

    private fun relativeY(view: View, scroll: ScrollView): Int {
        // Pre-draw anchoring needs this layout's coordinates. Window locations
        // can still reflect the previous RenderNode positions after a relayout.
        var y = 0f
        var child = view
        while (child !== scroll) {
            val parent = child.parent as? View ?: break
            y += child.top + child.translationY - parent.scrollY
            child = parent
        }
        return kotlin.math.round(y).toInt()
    }
}
