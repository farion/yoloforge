package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class IntentRetryTest {
    @Test
    fun failedWorkspaceAgentAndTargetGitCanBeRetriedWithoutAnAgentRole() {
        for (kind in listOf("prepare_workspace", "run_agent", "target_git")) {
            assertTrue(IntentState.RecoveryQueued.canRetry(kind, "failed", ""), kind)
        }
        assertTrue(IntentState.HandoffBlocked.canRetry("run_agent", "failed", "implementer"))
        assertTrue(
            IntentState.IntegrationRetry.canRetry("target_git", "failed", "approved-publication")
        )
    }

    @Test
    fun neitherMergerNorUnsupportedOrIncompleteCommandsCanBeRetried() {
        val ticket = IntentState.RecoveryQueued
        assertFalse(ticket.canRetry("run_agent", "failed", "merger"))
        assertFalse(ticket.canRetry("target_git", "failed", "merger"))
        assertFalse(ticket.canRetry("checkpoint", "failed", ""))
        assertFalse(ticket.canRetry("", "failed", ""))
        for (state in listOf("", "pending", "accepted", "succeeded")) {
            assertFalse(ticket.canRetry("run_agent", state, "implementer"), state)
        }
    }

    @Test
    fun commandOutcomeCannotOverrideTicketActions() {
        assertFalse(IntentState.Done.canRetry("run_agent", "failed", "implementer"))
        for (ticket in listOf(IntentState.ValidationBlocked, IntentState.ValidationExhausted)) {
            assertFalse(ticket.canRetry("run_agent", "succeeded", "implementer"))
            assertFalse(ticket.canRetry("run_agent", "failed", "reviewer"))
        }
    }
}
