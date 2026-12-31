package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ActivityRestorationTest {
    @Test
    fun existingBundleNavigationRestoresEditorWithoutCopyingDraftText() {
        val source =
            JSONObject()
                .put("factory", "https://factory")
                .put("project", "p")
                .put("editIntent", "intent")
                .put("compose", true)
                .put("prompt", "not navigation state")
        val state = ActivityRestoration()
        state.restore(NavigationSnapshot.fromLegacyJson(source))
        assertEquals("https://factory", state.endpoint)
        assertEquals("intent", state.editor)
        assertTrue(state.compose)
        assertFalse(state.endpointChanged("https://factory"))
        assertTrue(state.endpointChanged("https://other"))
        assertEquals("intent", state.takeEditor())
        assertNull(state.takeEditor())
        assertFalse(state.compose)
    }

    @Test
    fun newIntentRestoresWithoutAnEditId() {
        val state = ActivityRestoration()
        state.restore(NavigationSnapshot(destination = NavigationDestination.Editor(null)))
        assertTrue(state.compose)
        assertNull(state.editor)
        state.resetEditor()
        assertFalse(state.compose)
    }

    @Test
    fun sessionPaneAndIntegratorAreConsumedOnlyOnce() {
        val state = ActivityRestoration()
        state.restore(
            NavigationSnapshot(
                restoreConversation = true,
                sessionPane = IntentPane.ORCHESTRATOR,
                sessionIntegrator = true,
            )
        )
        assertTrue(state.conversation)
        assertEquals(RestoredConversation(IntentPane.ORCHESTRATOR, true), state.takeConversation())
        assertFalse(state.conversation)
        assertEquals(RestoredConversation(IntentPane.SESSION, false), state.takeConversation())
    }

    @Test
    fun switchingFactoriesDropsPendingRestorationCompletely() {
        val state = ActivityRestoration()
        state.restore(
            NavigationSnapshot(
                endpoint = "old",
                destination = NavigationDestination.Editor("edit"),
                restoreConversation = true,
                sessionIntegrator = true,
            )
        )
        state.clear()
        assertNull(state.endpoint)
        assertNull(state.editor)
        assertFalse(state.compose)
        assertFalse(state.conversation)
        assertFalse(state.integrator)
        assertFalse(state.endpointChanged("new"))
    }

    @Test
    fun normalizedDestinationPriorityRemainsTheSameAsTheJavaBundleBoundary() {
        val state = ActivityRestoration()
        state.restore(
            NavigationSnapshot.fromLegacyJson(
                JSONObject().put("connectionDetails", true).put("editIntent", "hidden")
            )
        )
        assertNull(state.editor)
        assertFalse(state.compose)
    }
}
