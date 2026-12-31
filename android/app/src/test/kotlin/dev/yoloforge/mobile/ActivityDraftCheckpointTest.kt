package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class ActivityDraftCheckpointTest {
    private class Drafts(private val fail: String? = null) : ActivityDraftCheckpoint.Host {
        val events = ArrayList<String>()

        private fun record(name: String) {
            events.add(name)
            if (name == fail) throw IllegalStateException("disk write failed")
        }

        override fun saveIntent() = record("intent")

        override fun inlineDrafts() = listOf({ record("inline1") }, { record("inline2") })

        override fun saveReply() = record("reply")

        override fun rememberViewport() = record("viewport")

        override fun failed() {
            events.add("error")
        }
    }

    @Test
    fun pauseSavesEveryDraftBeforeRememberingTheViewport() {
        val drafts = Drafts()
        ActivityDraftCheckpoint(drafts).pause()
        assertEquals(listOf("intent", "inline1", "inline2", "reply", "viewport"), drafts.events)
    }

    @Test
    fun stateSaveDoesNotIntroduceAnExtraReplyDraftWrite() {
        val drafts = Drafts()
        ActivityDraftCheckpoint(drafts).saveState()
        assertEquals(listOf("intent", "inline1", "inline2", "viewport"), drafts.events)
    }

    @Test
    fun failedIntentWriteStillPreservesTheViewportAndReportsTheFailure() {
        val drafts = Drafts("intent")
        ActivityDraftCheckpoint(drafts).pause()
        assertEquals(listOf("intent", "error", "viewport"), drafts.events)
    }

    @Test
    fun failedInlineWriteDoesNotRunLaterDraftCallbacks() {
        val drafts = Drafts("inline1")
        ActivityDraftCheckpoint(drafts).saveState()
        assertEquals(listOf("intent", "inline1", "error", "viewport"), drafts.events)
    }

    @Test
    fun failedReplyWriteDoesNotSuppressViewportPreservation() {
        val drafts = Drafts("reply")
        ActivityDraftCheckpoint(drafts).pause()
        assertEquals(
            listOf("intent", "inline1", "inline2", "reply", "error", "viewport"),
            drafts.events,
        )
    }
}
