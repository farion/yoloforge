package dev.yoloforge.mobile

import android.content.Context
import android.view.MotionEvent
import android.view.View
import java.util.function.BooleanSupplier
import java.util.function.Predicate
import java.util.function.Supplier

/** Dispatches exactly one synthetic child cancellation when an edge gesture opens navigation. */
internal class ActivityTouchNavigation(
    context: Context,
    root: Supplier<View?>,
    private val available: BooleanSupplier,
    private val open: Runnable,
    private val platform: Predicate<MotionEvent>,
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
                if (available.asBoolean) edge.start(event.x, event.y, edgeWidth.toFloat()) else edge.cancel()
            }
            MotionEvent.ACTION_POINTER_DOWN -> edge.cancel()
        }
        if (event.actionMasked == MotionEvent.ACTION_MOVE && edge.move(event.x, event.y, threshold.toFloat())) {
            val cancel = MotionEvent.obtain(event)
            try {
                cancel.action = MotionEvent.ACTION_CANCEL
                platform.test(cancel)
            } finally { cancel.recycle() }
            open.run()
            opened = true
        }
        if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) edge.cancel()
        return if (opened) true else platform.test(event)
    }
}
