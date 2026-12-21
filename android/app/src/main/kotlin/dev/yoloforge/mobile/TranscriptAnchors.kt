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
            val key = child.tag ?: continue
            val y = relativeY(child, scroll)
            if (y + child.height > 0 && y < scroll.height) return Anchor(key, y)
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
        OneShotPreDrawListener.add(scroll) {
            val child = if (current.asBoolean) messages.findViewWithTag<View>(anchor.key()) else null
            if (child != null) scroll.scrollBy(0, relativeY(child, scroll) - anchor.y())
            complete.accept(child != null)
        }
        scroll.invalidate()
    }

    @JvmStatic
    fun offset(scroll: ScrollView, y: Int, current: BooleanSupplier, complete: Runnable) {
        OneShotPreDrawListener.add(scroll) {
            if (current.asBoolean) { scroll.scrollTo(0, y); complete.run() }
        }
        scroll.invalidate()
    }

    private fun relativeY(view: View, scroll: ScrollView): Int {
        val position = IntArray(2)
        val viewport = IntArray(2)
        view.getLocationInWindow(position)
        scroll.getLocationInWindow(viewport)
        return position[1] - viewport[1]
    }
}
