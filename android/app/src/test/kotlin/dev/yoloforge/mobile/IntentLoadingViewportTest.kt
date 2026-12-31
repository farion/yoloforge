package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.widget.TextView
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class IntentLoadingViewportTest {
    @Test
    fun historySkeletonFillsTheAvailableTranscriptViewport() {
        val host =
            org.robolectric.Robolectric.buildActivity(
                    androidx.activity.ComponentActivity::class.java
                )
                .setup()
        try {
            val activity = host.get()
            val viewport = ConversationViewport(activity)
            activity.setContentView(viewport)
            viewport.measure(
                View.MeasureSpec.makeMeasureSpec(480, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(620, View.MeasureSpec.EXACTLY),
            )
            viewport.layout(0, 0, 480, 620)
            val loading = viewport.getChildAt(1)
            assertEquals(480, loading.width)
            assertEquals(620, loading.height)
            val shapes = SkeletonGeometry.layout(ContentSkeleton.Kind.HISTORY, 480f, 620f)
            assertTrue(
                shapes.all {
                    it.x >= 10f && it.x + it.width <= 470f && it.y >= 8f && it.y + it.height <= 604f
                }
            )
            assertTrue(shapes.any { it.y > 144f })
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun firstPromptAndFollowupsRemainVisibleWhileChatArchiveLoads() {
        val viewport = ConversationViewport(ApplicationProvider.getApplicationContext())
        val chat = JSONObject()
        viewport.showInitialHistory(true, chat, false)
        assertEquals(View.VISIBLE, viewport.scroll.visibility)
        chat.put("selection", JSONObject())
        viewport.showInitialHistory(true, chat, true)
        assertEquals(View.VISIBLE, viewport.scroll.visibility)
        chat.put("root_command_id", "root")
        viewport.showInitialHistory(true, chat, true)
        assertEquals(View.VISIBLE, viewport.scroll.visibility)
        viewport.showInitialHistory(true, chat, false)
        assertEquals(View.INVISIBLE, viewport.scroll.visibility)
        viewport.showInitialHistory(false, chat, true)
        assertEquals(View.VISIBLE, viewport.scroll.visibility)
        viewport.showInitialHistory(true, null, true)
        assertEquals(View.INVISIBLE, viewport.scroll.visibility)
    }

    @Test
    fun integrationReadinessBelongsToTheSelectedIntentAndRefreshPropagatesIt() {
        val intent = JSONObject().put("id", "selected")
        val context = JSONObject().put("intent", intent).put("integration_pending", true)
        val snapshot = JSONObject().put("_intent_context", context)
        assertTrue(IntentSessionContext.integrationPending(snapshot, intent))
        assertFalse(
            IntentSessionContext.integrationPending(snapshot, JSONObject().put("id", "other"))
        )
        val refreshed =
            IntentSessionContext.refreshPhases(
                context,
                JSONObject().put("integration_pending", false),
            )
        assertFalse(refreshed.optBoolean("integration_pending"))
    }

    @Test
    fun previewsAndPromptTextDoNotCompleteTheInitialArchiveRead() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val viewport = ConversationViewport(context)
        viewport.scroll.addView(TextView(context).apply { text = "Old preview and initial prompt" })
        viewport.showLoading(true)
        assertEquals(View.INVISIBLE, viewport.scroll.visibility)
        viewport.showPromptHint(true)
        assertEquals(View.GONE, viewport.startPanel.visibility)
        viewport.showLoading(false)
        assertEquals(View.VISIBLE, viewport.scroll.visibility)
        assertEquals(
            "Old preview and initial prompt",
            (viewport.scroll.getChildAt(0) as TextView).text,
        )
    }

    @Test
    fun readersRetainTheirReadinessAcrossBackgroundRefreshes() {
        val state = IntentHistoryState()
        state.page = ConversationHistory.Page(emptyList(), false, true)
        assertFalse(state.contextLoaded)
        assertFalse(state.detailsLoaded)
        assertFalse(state.inputsLoaded)
        assertFalse(state.eventsLoaded)
        state.contextLoaded = true
        state.detailsLoaded = true
        state.inputsLoaded = true
        state.eventsLoaded = true
        val archive = state.page
        assertNotNull(archive)
        // Background requests retain successful area readiness and its content.
        state.older = true
        assertSame(archive, state.page)
        assertTrue(
            state.contextLoaded && state.detailsLoaded && state.inputsLoaded && state.eventsLoaded
        )
    }

    @Test
    fun completeDocumentIsRevealedOnlyAfterLayoutAtTheEnd() {
        val host =
            org.robolectric.Robolectric.buildActivity(
                    androidx.activity.ComponentActivity::class.java
                )
                .setup()
        try {
            val activity = host.get()
            val viewport = ConversationViewport(activity)
            activity.setContentView(viewport)
            val content =
                android.widget.LinearLayout(activity).apply {
                    orientation = android.widget.LinearLayout.VERTICAL
                    addView(
                        TextView(activity).apply { text = "Complete Intent history" },
                        android.widget.LinearLayout.LayoutParams(-1, 2400),
                    )
                }
            viewport.scroll.addView(content)
            viewport.showPreparedHistory()
            assertEquals(View.INVISIBLE, viewport.scroll.visibility)
            assertEquals(View.VISIBLE, viewport.getChildAt(1).visibility)
            viewport.measure(
                View.MeasureSpec.makeMeasureSpec(480, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(620, View.MeasureSpec.EXACTLY),
            )
            viewport.layout(0, 0, 480, 620)
            assertEquals(View.INVISIBLE, viewport.scroll.visibility)
            viewport.viewTreeObserver.dispatchOnPreDraw()
            assertEquals(View.VISIBLE, viewport.scroll.visibility)
            assertEquals(View.GONE, viewport.getChildAt(1).visibility)
            assertTrue(viewport.scroll.endOffset() > 0)
            assertEquals(viewport.scroll.endOffset(), viewport.scroll.scrollY)
            assertTrue(viewport.scroll.following)
        } finally {
            host.pause().stop().destroy()
        }
    }
}
