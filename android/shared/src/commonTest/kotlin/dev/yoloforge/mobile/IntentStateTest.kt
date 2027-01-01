package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

class IntentStateTest {
    @Test
    fun validationNamesItsOwnRunnerWhileFactoryStatesKeepTheirOrigin() {
        for (state in
            listOf(IntentState.IntegrationCheckPreparing, IntentState.IntegrationCheckRunning)) {
            assertEquals("Laptop", state.integrationActor("Laptop"))
            assertEquals("Runner", state.integrationActor(null))
        }
        for (state in
            listOf(
                IntentState.IntegrationCheckQueued,
                IntentState.IntegrationRepairQueued,
                IntentState.IntegrationRepairRunning,
                IntentState.IntegrationBug,
            )) {
            assertEquals("Factory", state.integrationActor("Laptop"))
        }
        assertEquals(null, IntentState.InProgress.integrationActor("Laptop"))
    }

    @Test
    fun integrationBugIsRedImmediatelyAndDoesNotInventAUserQuestion() {
        val state = IntentState.parse("integration_bug")
        assertEquals("Bug erkannt", state.label(true))
        assertEquals("Bug detected", state.label(false))
        assertEquals("error", state.presentationStatus(100L, 100L))
        assertEquals("error", state.presentationStatus(100L, Long.MAX_VALUE))
        assertEquals(FactoryColors.RED, intentPillColor(state))
        assertEquals(true, state.isCandidatePhase)
        assertEquals(true, state.requiresAttention())
        assertEquals(false, state.milestoneWorking)
        assertEquals(false, state.permits("answer"))
        assertEquals("in_progress", state.lifecycle)
    }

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
