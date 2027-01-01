package dev.yoloforge.mobile

import android.content.Context
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.core.view.doOnPreDraw
import androidx.core.view.isNotEmpty
import androidx.core.view.isVisible

/** Native transcript host retained while rich transcript blocks migrate independently. */
internal class ConversationViewport(context: Context) : FrameLayout(context) {
    private val latest = androidx.compose.ui.platform.ComposeView(context)
    private val promptHint =
        CollectionContent(context).apply {
            show(listOf("Starte mit prompten ...")) {
                androidx.compose.foundation.layout.Box(
                    androidx.compose.ui.Modifier.fillMaxWidth(),
                    contentAlignment = androidx.compose.ui.Alignment.Center,
                ) {
                    IntentLiteralScreen("Starte mit prompten ...", FactoryStyle.MUTED)
                }
            }
        }
    private val loading = ContentSkeleton(context, SkeletonKind.HISTORY)
    val startPanel = LinearLayout(context)
    val scroll = TranscriptScroll(context)
    private var history: TranscriptList? = null

    fun installHistory(page: LinearLayout, transcript: LinearLayout): TranscriptList {
        scroll.removeView(page)
        removeView(scroll)
        val header = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        while (page.isNotEmpty()) {
            val child = page.getChildAt(0)
            page.removeViewAt(0)
            header.addView(child)
            if (child === transcript) break
        }
        return TranscriptList(context) { scroll.updateLatestLink() }
            .also {
                history = it
                it.install(header, page)
                it.visibility = scroll.visibility
                addView(it, 0, LayoutParams(-1, -1))
            }
    }

    init {
        addView(scroll, LayoutParams(-1, -1))
        loading.visibility = View.VISIBLE
        addView(loading, LayoutParams(-1, -1))
        startPanel.orientation = LinearLayout.VERTICAL
        startPanel.gravity = Gravity.CENTER_HORIZONTAL
        startPanel.visibility = View.GONE
        startPanel.addView(promptHint, LinearLayout.LayoutParams(-1, -2))
        addView(startPanel, LayoutParams(-1, -2, Gravity.CENTER))
        latest.visibility = View.INVISIBLE
        latest.elevation = FactoryStyle.dp(context, 4).toFloat()
        val overlay = LayoutParams(-2, -2, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
        overlay.bottomMargin = FactoryStyle.dp(context, 8)
        addView(latest, overlay)
        latest.setViewCompositionStrategy(
            androidx.compose.ui.platform.ViewCompositionStrategy
                .DisposeOnDetachedFromWindowOrReleasedFromPool
        )
        latest.setContent {
            YoloTheme {
                androidx.compose.material3.Button(
                    onClick = { history?.jumpToEnd() ?: scroll.jumpToEnd() },
                    shape = FactoryControlShape,
                ) {
                    androidx.compose.material3.Text(
                        androidx.compose.ui.res.stringResource(R.string.conversation_jump_end)
                    )
                }
            }
        }
        showLoading(true)
    }

    fun showPromptHint(show: Boolean) {
        startPanel.visibility =
            if (show && loading.visibility != View.VISIBLE) View.VISIBLE else View.GONE
    }

    fun showInitialHistory(
        awaitingArchive: Boolean,
        direct: org.json.JSONObject?,
        hasLocalPrompt: Boolean,
    ) {
        val needsHistory = direct == null || (!direct.isNull("root_command_id") && !hasLocalPrompt)
        showLoading(awaitingArchive && needsHistory)
    }

    fun showLoading(show: Boolean) {
        loading.visibility = if (show) View.VISIBLE else View.GONE
        (history ?: scroll).visibility = if (show) View.INVISIBLE else View.VISIBLE
        scroll.updateLatestLink()
        if (show) showPromptHint(false)
    }

    /** Keep the skeleton until the new document has its final measured bounds. */
    fun showPreparedHistory() {
        (history ?: scroll).doOnPreDraw {
            if (history == null) scroll.jumpToEnd()
            showLoading(false)
        }
    }

    inner class TranscriptScroll(context: Context) : ScrollView(context) {
        var following = true
            private set

        private var layingOut = false

        init {
            isFillViewport = true
        }

        fun jumpToEnd() {
            following = true
            scrollTo(0, endOffset())
            updateLatestLink()
        }

        fun pauseFollowing() {
            following = false
            updateLatestLink()
        }

        fun restoreReadingPosition(delta: Int) {
            scrollBy(0, delta)
            // A shorter layout can clamp the reader to the end without the
            // reader asking to follow future messages.
            pauseFollowing()
        }

        fun endOffset(): Int {
            val content = getChildAt(0) ?: return 0
            return (content.height - height + paddingTop + paddingBottom).coerceAtLeast(0)
        }

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            layingOut = true
            super.onLayout(changed, left, top, right, bottom)
            if (following) scrollTo(0, endOffset())
            layingOut = false
            updateLatestLink()
        }

        override fun onScrollChanged(x: Int, y: Int, oldX: Int, oldY: Int) {
            super.onScrollChanged(x, y, oldX, oldY)
            if (!layingOut) updatePosition()
        }

        private fun updatePosition() {
            following = scrollY >= endOffset()
            updateLatestLink()
        }

        fun updateLatestLink() {
            latest.visibility =
                if ((history?.following ?: following) || loading.isVisible) View.INVISIBLE
                else View.VISIBLE
        }
    }
}
