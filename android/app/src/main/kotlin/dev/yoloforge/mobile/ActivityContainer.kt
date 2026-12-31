package dev.yoloforge.mobile

import android.app.Activity
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

internal object ActivityContainerBounds {
    fun surfaceWidth(screenWidthDp: Int, capPixels: Int): Int =
        if (screenWidthDp > 960) capPixels else -1
}

/**
 * Activity placement boundary for header, legacy feature hosts and the conversation viewport. Owns
 * no navigation, requests, drafts or delivery state.
 */
internal class ActivityContainer(
    activity: Activity,
    scrollContent: Boolean,
    conversation: Boolean,
) {
    val frame = FrameLayout(activity).apply { setBackgroundColor(FactoryStyle.PANEL) }
    val surface = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
    val header = ActivityHeader(activity)
    val page = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
    val pageBody: View

    init {
        applyInsets(frame)
        frame.addView(
            surface,
            FrameLayout.LayoutParams(
                ActivityContainerBounds.surfaceWidth(
                    activity.resources.configuration.screenWidthDp,
                    FactoryStyle.dp(activity, 960),
                ),
                -1,
                Gravity.CENTER_HORIZONTAL,
            ),
        )
        surface.addView(header, LinearLayout.LayoutParams(-1, FactoryStyle.dp(activity, 54)))
        surface.addView(
            View(activity).apply { setBackgroundColor(FactoryStyle.LINE) },
            LinearLayout.LayoutParams(-1, FactoryStyle.dp(activity, 1)),
        )
        if (scrollContent) {
            val scroll: ScrollView
            if (conversation) {
                val viewport = ConversationViewport(activity)
                scroll = viewport.scroll
                pageBody = viewport
            } else {
                scroll = ScrollView(activity).apply { isFillViewport = true }
                pageBody = scroll
            }
            val inset = FactoryStyle.dp(activity, 14)
            page.setPadding(inset, inset, inset, inset)
            scroll.addView(page)
        } else pageBody = page
        surface.addView(pageBody, LinearLayout.LayoutParams(-1, 0, 1f))
        activity.setContentView(frame)
    }

    companion object {
        fun applyInsets(view: View) {
            val left = view.paddingLeft
            val top = view.paddingTop
            val right = view.paddingRight
            val bottom = view.paddingBottom
            ViewCompat.setOnApplyWindowInsetsListener(view) { target, insets ->
                val edges =
                    insets.getInsets(
                        WindowInsetsCompat.Type.systemBars() or
                            WindowInsetsCompat.Type.displayCutout() or
                            WindowInsetsCompat.Type.ime()
                    )
                target.setPadding(
                    left + edges.left,
                    top + edges.top,
                    right + edges.right,
                    bottom + edges.bottom,
                )
                insets
            }
            ViewCompat.requestApplyInsets(view)
        }
    }
}
