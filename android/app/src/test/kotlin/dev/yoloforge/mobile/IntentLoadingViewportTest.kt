package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.widget.TextView
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.json.JSONObject

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class IntentLoadingViewportTest {
    @Test fun integrationReadinessBelongsToTheSelectedIntentAndRefreshPropagatesIt() {
        val intent = JSONObject().put("id", "selected")
        val context = JSONObject().put("intent", intent).put("integration_pending", true)
        val snapshot = JSONObject().put("_intent_context", context)
        assertTrue(IntentSessionContext.integrationPending(snapshot, intent))
        assertFalse(IntentSessionContext.integrationPending(snapshot, JSONObject().put("id", "other")))
        val refreshed = IntentSessionContext.refreshPhases(context,
            JSONObject().put("integration_pending", false))
        assertFalse(refreshed.optBoolean("integration_pending"))
    }

    @Test fun previewsAndPromptTextDoNotCompleteTheInitialArchiveRead() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val viewport = ConversationViewport(context)
        viewport.scroll.addView(TextView(context).apply { text = "Old preview and initial prompt" })
        viewport.showLoading(true)
        assertEquals(View.INVISIBLE, viewport.scroll.visibility)
        viewport.showPromptHint(true)
        assertEquals(View.GONE, viewport.startPanel.visibility)
        viewport.showLoading(false)
        assertEquals(View.VISIBLE, viewport.scroll.visibility)
        assertEquals("Old preview and initial prompt", (viewport.scroll.getChildAt(0) as TextView).text)
    }

    @Test fun nativeReadinessIsIndependentOfContextAndSupplementaryAreas() {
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
        assertTrue(state.contextLoaded && state.detailsLoaded && state.inputsLoaded && state.eventsLoaded)
    }
}
