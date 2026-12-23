package dev.yoloforge.mobile

import android.view.View
import android.view.ViewGroup
import android.widget.ScrollView
import androidx.core.view.OneShotPreDrawListener
import java.util.function.BooleanSupplier
import java.util.function.Consumer

/** Pixel anchoring is isolated from data reads and is applied only after layout. */
internal object TranscriptAnchors {
    data class Anchor(private val key: Any, private val y: Int) {
        fun key(): Any = key
        fun y(): Int = y
    }

    @JvmStatic
    fun capture(messages: ViewGroup, scroll: ScrollView): Anchor? {
        for (i in 0 until messages.childCount) {
            val child = messages.getChildAt(i)
            val y = relativeY(child, scroll)
            if (y + child.height > 0 && y < scroll.height) {
                (child as? ViewGroup)?.let { capture(it, scroll) }?.let { return it }
                child.tag?.let { return Anchor(it, y) }
            }
        }
        return null
    }

    @JvmStatic
    fun restore(
        messages: ViewGroup,
        scroll: ScrollView,
        anchor: Anchor,
        current: BooleanSupplier,
        complete: Consumer<Boolean>,
    ) {
        fun afterLayout() {
            OneShotPreDrawListener.add(scroll) {
                if (!current.asBoolean) {
                    complete.accept(false)
                } else if (pendingLayout(messages) || scroll.isLayoutRequested) {
                    // Compose can dispatch a native pre-draw before its AndroidView
                    // has measured a requested child layout. Do not consume the
                    // anchor against the previous layout.
                    afterLayout()
                } else {
                    val child = find(messages, anchor.key())
                    if (child != null) scroll.scrollBy(0, relativeY(child, scroll) - anchor.y())
                    complete.accept(child != null)
                }
            }
            scroll.postInvalidateOnAnimation()
        }
        afterLayout()
    }

    private fun pendingLayout(view: View): Boolean =
        view.visibility != View.GONE && (view.isLayoutRequested ||
            view is ViewGroup && (0 until view.childCount).any { pendingLayout(view.getChildAt(it)) })

    private fun find(parent: ViewGroup, key: Any): View? {
        parent.findViewWithTag<View>(key)?.let { return it }
        for (i in 0 until parent.childCount) {
            val child = parent.getChildAt(i)
            if (child is TranscriptDisclosure && child.containsAnchor(key)) return child
            if (child is ViewGroup) find(child, key)?.let { return it }
        }
        return null
    }

    @JvmStatic
    fun offset(scroll: ScrollView, y: Int, current: BooleanSupplier, complete: Runnable) {
        OneShotPreDrawListener.add(scroll) {
            if (current.asBoolean) { scroll.scrollTo(0, y); complete.run() }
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
