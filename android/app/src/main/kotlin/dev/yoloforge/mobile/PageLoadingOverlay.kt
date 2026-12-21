package dev.yoloforge.mobile

import android.annotation.SuppressLint
import android.graphics.Rect
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.widget.FrameLayout
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import java.util.IdentityHashMap

/** Placement/input boundary: only the header's Back action stays available while content loads. */
@SuppressLint("ViewConstructor")
internal class PageLoadingOverlay @JvmOverloads constructor(
    private val frame: FrameLayout,
    private val surface: View,
    private val header: View,
    private val back: View?,
    kind: ContentSkeleton.Kind? = null,
) : FrameLayout(frame.context) {
    private val enabled = IdentityHashMap<View, Boolean>()
    private val composed = java.util.Collections.newSetFromMap(IdentityHashMap<NavigationActionView, Boolean>())
    private var reason = "Die Ansicht wird gerade geladen."
    private val bounds = OnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> position() }
    private val availability = ViewTreeObserver.OnPreDrawListener { disable(header); true }

    init {
        disable(header)
        setBackgroundColor(if (kind == null) 0x99000000.toInt() else FactoryStyle.PANEL)
        isClickable = true
        if (kind == null) {
            addView(ComposeView(context).apply {
                setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
                setContent { YoloTheme { LoadingOverlayProgress() } }
            }, LayoutParams(FactoryStyle.dp(context, 40), FactoryStyle.dp(context, 40), Gravity.CENTER))
        } else addView(ContentSkeleton(context, kind), LayoutParams(-1, -1))
        frame.addView(this, LayoutParams(0, 0))
        surface.addOnLayoutChangeListener(bounds)
        header.viewTreeObserver.addOnPreDrawListener(availability)
        position()
    }

    private fun disable(view: View) {
        if (view === back) return
        if (view is NavigationActionView) {
            composed.add(view)
            view.loadingReason = reason
            return
        }
        if (view.isClickable || view.isFocusable) {
            enabled.putIfAbsent(view, view.isEnabled)
            view.isEnabled = false
        }
        if (view is ViewGroup) for (index in 0 until view.childCount) disable(view.getChildAt(index))
    }

    fun reason(value: String?) {
        reason = value ?: "Die Ansicht wird gerade geladen."
        composed.forEach { it.loadingReason = reason }
    }

    private fun position() {
        val rect = Rect()
        surface.getDrawingRect(rect)
        frame.offsetDescendantRectToMyCoords(surface, rect)
        val top = header.bottom + FactoryStyle.dp(context, 1)
        layoutParams = (layoutParams as LayoutParams).apply {
            width = surface.width
            height = maxOf(0, surface.height - top)
            leftMargin = rect.left - frame.paddingLeft
            topMargin = rect.top + top - frame.paddingTop
        }
    }

    fun dismiss() {
        surface.removeOnLayoutChangeListener(bounds)
        if (header.viewTreeObserver.isAlive) header.viewTreeObserver.removeOnPreDrawListener(availability)
        frame.removeView(this)
        enabled.forEach { (view, wasEnabled) -> view.isEnabled = wasEnabled }
        enabled.clear()
        composed.forEach { it.loadingReason = null }
        composed.clear()
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.action == MotionEvent.ACTION_UP) performClick()
        return true
    }

    override fun performClick(): Boolean { super.performClick(); return true }
}

@Composable
private fun LoadingOverlayProgress() {
    val label = stringResource(R.string.content_loading)
    CircularProgressIndicator(Modifier.semantics { contentDescription = label })
}
