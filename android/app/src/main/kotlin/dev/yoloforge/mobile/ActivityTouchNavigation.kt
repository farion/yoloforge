package dev.yoloforge.mobile

import android.content.Context
import android.view.MotionEvent
import android.view.View

/** Dispatches exactly one synthetic child cancellation when an edge gesture opens navigation. */
internal class ActivityTouchNavigation(
    context: Context,
    root: () -> View?,
    private val available: () -> Boolean,
    private val open: () -> Unit,
    private val platform: (MotionEvent) -> Boolean,
) {
    private val help by lazy { FactoryStyle.disabledTooltips(context, root) }
    private val edge = EdgeNavigation()
    private val edgeWidth by lazy { FactoryStyle.dp(context, 24) }
    private val threshold by lazy { FactoryStyle.dp(context, 48) }
    private var opened = false

    fun dispatch(event: MotionEvent): Boolean {
        help.onTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                opened = false
                if (available()) edge.start(event.x, event.y, edgeWidth.toFloat())
                else edge.cancel()
            }
            MotionEvent.ACTION_POINTER_DOWN -> edge.cancel()
        }
        if (
            event.actionMasked == MotionEvent.ACTION_MOVE &&
                edge.move(event.x, event.y, threshold.toFloat())
        ) {
            val cancel = MotionEvent.obtain(event)
            try {
                cancel.action = MotionEvent.ACTION_CANCEL
                platform(cancel)
            } finally {
                cancel.recycle()
            }
            open()
            opened = true
        }
        if (
            event.actionMasked == MotionEvent.ACTION_UP ||
                event.actionMasked == MotionEvent.ACTION_CANCEL
        )
            edge.cancel()
        return if (opened) true else platform(event)
    }
}
