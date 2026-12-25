package dev.yoloforge.mobile

import android.app.Instrumentation
import android.content.Context
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test


class ConversationViewportTest {
    @get:Rule
    val host: AttachedActivityViews = AttachedActivityViews()
    @Test
    fun neutralLoadingDoesNotResizeTheTranscript() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync(Runnable {
            val viewport = ConversationViewport(host.context())
            host.attach(viewport)
            var spinner: ContentSkeleton? = null
            for (i in 0..<viewport.getChildCount()) if (viewport.getChildAt(i) is ContentSkeleton) spinner =
                viewport.getChildAt(i) as ContentSkeleton
            assertNotNull(spinner)
            assertEquals(View.VISIBLE.toLong(), requireNotNull(spinner).getVisibility().toLong())
            assertEquals(View.INVISIBLE.toLong(), viewport.scroll.getVisibility().toLong())

            viewport.showLoading(true)
            viewport.measure(
                View.MeasureSpec.makeMeasureSpec(480, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(620, View.MeasureSpec.EXACTLY)
            )
            viewport.layout(0, 0, 480, 620)
            assertEquals(View.VISIBLE.toLong(), requireNotNull(spinner).getVisibility().toLong())
            assertEquals(240.0, ((requireNotNull(spinner).getLeft() + requireNotNull(spinner).getRight()) / 2).toDouble(), 1.0)
            assertEquals(0, requireNotNull(spinner).getTop().toLong())
            assertEquals(480, viewport.scroll.getWidth().toLong())
            assertEquals(620, viewport.scroll.getHeight().toLong())
            viewport.showLoading(false)
            assertEquals(View.GONE.toLong(), requireNotNull(spinner).getVisibility().toLong())
            assertEquals(View.VISIBLE.toLong(), viewport.scroll.getVisibility().toLong())

        })
    }

    @Test
    fun loadingExcludesContentHintAndJumpActionAcrossUpdates() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync(Runnable {
            val context = host.context()
            val viewport = ConversationViewport(context)
            host.attach(viewport)
            val messages = LinearLayout(context)
            messages.setOrientation(LinearLayout.VERTICAL)
            viewport.scroll.addView(messages)
            val message = TextView(context)
            message.setText("Already rendered content")
            messages.addView(message, LinearLayout.LayoutParams(-1, 2000))
            val layout = Runnable {
                viewport.measure(
                    View.MeasureSpec.makeMeasureSpec(480, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(620, View.MeasureSpec.EXACTLY)
                )
                viewport.layout(0, 0, 480, 620)

            }
            val jump = viewport.getChildAt(3)
            viewport.showLoading(false)
            layout.run()
            viewport.scroll.scrollTo(0, 300)
            assertEquals(View.VISIBLE.toLong(), jump.getVisibility().toLong())
            for (i in 0..1) {
                viewport.showLoading(true)
                viewport.showPromptHint(true)
                messages.addView(TextView(context))
                layout.run()
                assertEquals(View.VISIBLE.toLong(), viewport.getChildAt(1).getVisibility().toLong())
                assertEquals(View.INVISIBLE.toLong(), viewport.scroll.getVisibility().toLong())
                assertEquals(View.GONE.toLong(), viewport.startPanel.getVisibility().toLong())
                assertEquals(View.INVISIBLE.toLong(), jump.getVisibility().toLong())
                assertEquals(300, viewport.scroll.getScrollY().toLong())
                assertSame(message, messages.getChildAt(0))
                viewport.showLoading(false)
                assertEquals(View.GONE.toLong(), viewport.getChildAt(1).getVisibility().toLong())
                assertEquals(View.VISIBLE.toLong(), viewport.scroll.getVisibility().toLong())
                assertEquals(View.VISIBLE.toLong(), jump.getVisibility().toLong())
                assertEquals(300, viewport.scroll.getScrollY().toLong())
            }
            viewport.showPromptHint(true)
            assertEquals(View.VISIBLE.toLong(), viewport.startPanel.getVisibility().toLong())

        })
    }
}
