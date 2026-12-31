package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

class IntentStateTest {
    @Test
    fun removedOrFutureStateCodesAreRejectedInsteadOfInventingAStatus() {
        for (code in
            listOf(
                null,
                "blocked",
                "target_main_blocked",
                "discussion_uncertain",
                "implementation_uncertain",
                "unknown_future_state",
            )) {
            assertFailsWith<IllegalArgumentException> { IntentState.parse(code) }
        }
        assertEquals("Wartet auf Integration", IntentState.IntegrationQueued.label(true))
        assertEquals("technical", IntentState.IntegrationQueued.pillStatus())
    }

    @Test
    fun waitsChangeColorAtTheirOwnDeadlineExceptForCompactionReconciliation() {
        val since = 1_000_000L
        for ((state, duration) in
            listOf(
                IntentState.WaitingRunner to 60_000L,
                IntentState.IntegrationQueued to 300_000L,
                IntentState.DiscussionQueued to 900_000L,
            )) {
            assertEquals(
                "waiting",
                state.presentationStatus(since, since + duration - 1),
                state.code,
            )
            assertEquals("technical", state.presentationStatus(since, since + duration), state.code)
        }
        assertEquals(
            "waiting",
            IntentState.ExecutionCompactionReconciling.presentationStatus(since, Long.MAX_VALUE),
        )
    }
}
