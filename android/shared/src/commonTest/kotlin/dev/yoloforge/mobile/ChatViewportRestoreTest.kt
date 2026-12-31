package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class ChatViewportRestoreTest {
    @Test
    fun followingLatestDoesNotReplayOlderPagesOrForceAnOldAnchor() {
        val plan =
            ChatViewportRestore.plan(ChatViewportState(anchor = "message/old/0"), emptySet(), true)
        assertEquals(ChatViewportRestore.Action.FOLLOW, plan.action)
    }

    @Test
    fun stableBlockAnchorKeepsItsNegativePixelOffset() {
        val saved = ChatViewportState("message/reply/3", -24, false, 900)
        assertEquals(
            ChatViewportRestore.Plan(ChatViewportRestore.Action.ANCHOR, "message/reply/3", -24),
            ChatViewportRestore.plan(saved, setOf("message/reply/3"), true),
        )
    }

    @Test
    fun streamingBlockReplacementUsesSameMessageInsteadOfReadingUnrelatedHistory() {
        val saved = ChatViewportState("message/reply/3", -24, false, 900)
        val plan =
            ChatViewportRestore.plan(saved, linkedSetOf("message/other/0", "message/reply/1"), true)
        assertEquals(ChatViewportRestore.Action.ANCHOR, plan.action)
        assertEquals("message/reply/1", plan.key)
        assertEquals(-24, plan.offset)
    }

    @Test
    fun missingAnchorRequestsOlderContentOnlyWhileArchiveCursorCanAdvance() {
        val saved = ChatViewportState("message/older/0", -4, false, 900)
        assertEquals(
            ChatViewportRestore.Action.OLDER,
            ChatViewportRestore.plan(saved, emptySet(), true).action,
        )
        assertEquals(
            ChatViewportRestore.Plan(ChatViewportRestore.Action.OFFSET, offset = 900),
            ChatViewportRestore.plan(saved, emptySet(), false),
        )
    }

    @Test
    fun aViewportWithoutTaggedRowsDoesNotReplayEntireArchive() {
        val saved = ChatViewportState(following = false, scrollY = 500)
        assertEquals(
            ChatViewportRestore.Plan(ChatViewportRestore.Action.OFFSET, offset = 500),
            ChatViewportRestore.plan(saved, emptySet(), true),
        )
    }

    @Test
    fun olderOrMalformedSavedStateCannotCrashNewVersion() {
        assertEquals(ChatViewportState(), ChatViewportCodec.restore("{", "chat"))
        assertEquals(ChatViewportState(), ChatViewportCodec.restore(null, "chat"))
        assertEquals(
            ChatViewportState(),
            ChatViewportCodec.restore("""{"route":"other"}""", "chat"),
        )
        val old = ChatViewportCodec.restore("""{"route":"chat","scrollY":-1}""", "chat")
        assertTrue(old.following)
        assertEquals(0, old.scrollY)
    }
}
