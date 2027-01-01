package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class SyncCliTest {
    @Test
    fun expandedOutputContainsUnambiguousTimestampSourceAndOriginalText() {
        assertEquals(
            "[2026-01-01T00:00:00Z] Runner Linux ·  git fetch ",
            SyncCliLine("Runner Linux", " git fetch ", 1767225600000L).formatted(),
        )
        assertEquals("[—] Desktop · output", SyncCliLine("Desktop", "output", 0).formatted())
    }

    @Test
    fun cursorUsesTheFullUnsignedRangeAndPreservesOutput() {
        val batch =
            SyncCliBatch.decode(
                """{"cursor":18446744073709551615,"lines":[{"source":"Runner Linux","text":"fatal: connection reset","at_ms":1234}],"truncated":false}"""
            )
        assertEquals(ULong.MAX_VALUE, batch.cursor)
        assertEquals(
            listOf(SyncCliLine("Runner Linux", "fatal: connection reset", 1234)),
            batch.lines,
        )
        assertEquals(ULong.MAX_VALUE, SyncCliFeed().append(batch).cursor)
    }

    @Test
    fun previewShowsOnlyLastThreeNonemptyLinesAndFilterDoesNotChangeCursor() {
        val feed =
            SyncCliFeed()
                .append(
                    SyncCliBatch(
                        9u,
                        listOf(
                            SyncCliLine("Desktop", "fetch", 1),
                            SyncCliLine("Runner", "merge", 2),
                            SyncCliLine("Desktop", "   ", 3),
                            SyncCliLine("Runner", "done", 4),
                            SyncCliLine("Desktop", "push", 5),
                        ),
                        false,
                    )
                )
        assertEquals(listOf("merge", "done", "push"), feed.preview().map { it.text })
        assertEquals(listOf("fetch", "   ", "push"), feed.visible("Desktop").map { it.text })
        assertEquals(listOf("Desktop", "Runner"), feed.sources())
        assertEquals(9uL, feed.cursor)
    }

    @Test
    fun boundedBufferAnnouncesBothServerAndLocalTruncation() {
        val lines = (1..4001).map { SyncCliLine("Runner", "$it", it.toLong()) }
        val feed = SyncCliFeed().append(SyncCliBatch(4001u, lines, false))
        assertTrue(feed.truncated)
        assertEquals(4000, feed.lines.size)
        assertEquals("2", feed.lines.first().text)
        assertEquals("4001", feed.lines.last().text)
        assertTrue(SyncCliFeed().append(SyncCliBatch(1u, emptyList(), true)).truncated)
        val large =
            SyncCliFeed()
                .append(
                    SyncCliBatch(
                        2u,
                        listOf(
                            SyncCliLine("Runner", "x".repeat(SyncCliFeed.MAX_CHARACTERS), 1),
                            SyncCliLine("Runner", "finished", 2),
                        ),
                        false,
                    )
                )
        assertEquals(listOf("finished"), large.lines.map { it.text })
        assertTrue(large.truncated)
    }

    @Test
    fun staleCursorCannotRepeatEarlierOutput() {
        val feed = SyncCliFeed(cursor = 10u)
        assertFailsWith<IllegalArgumentException> {
            feed.append(SyncCliBatch(9u, listOf(SyncCliLine("Runner", "old", 1)), false))
        }
    }

    @Test
    fun sourceResetReplacesOldOutputAndContinuesAtNewCursor() {
        val old =
            SyncCliFeed()
                .append(
                    SyncCliBatch(100u, listOf(SyncCliLine("Old runner", "old output", 1)), false)
                )
        val reset =
            old.append(SyncCliBatch(2u, listOf(SyncCliLine("Runner", "restarted", 2)), true))
        assertEquals(2uL, reset.cursor)
        assertEquals(listOf("restarted"), reset.lines.map { it.text })
        assertEquals(listOf("Runner"), reset.sources())
        assertTrue(reset.truncated)
        val continued =
            reset.append(SyncCliBatch(3u, listOf(SyncCliLine("Runner", "continued", 3)), false))
        assertEquals(3uL, continued.cursor)
        assertEquals(listOf("restarted", "continued"), continued.lines.map { it.text })
    }
}
