package dev.yoloforge.mobile

import kotlin.test.*

class PromptDeliveryTest {
    @Test
    fun intentDefaultsToNextModelStepButChatKeepsQueue() {
        for (mode in mutableListOf<String>("queue", "steer", "interrupt", "cancel")) {
            assertEquals(mode, PromptDelivery.effective(mode, false))
            assertEquals(
                if (mode == "queue") "steer" else mode,
                PromptDelivery.effective(mode, true),
            )
        }
    }

    @Test
    fun terminalDeliveryNeverRestoresAProvisionalPromptOutsideTheHistoryWindow() {
        for (state in mutableListOf<String>("delivered", "cancelled")) assertTrue(
            PromptDelivery.isTerminal(state)
        )
        for (state in
            mutableListOf<String>("preparing", "queue", "steer", "interrupting")) assertFalse(
            PromptDelivery.isTerminal(state)
        )
    }

    @Test
    fun normalSendNeverInheritsThePreviousShortcut() {
        assertEquals("steer", PromptDelivery.shortcut(true, false, false, false, true, 0))
        assertEquals("interrupt", PromptDelivery.shortcut(true, true, false, false, true, 0))
        assertEquals("queue", PromptDelivery.shortcut(false, false, false, false, true, 0))
    }

    @Test
    fun newlineReleaseAndRepeatNeverDeliverTwice() {
        assertNull(PromptDelivery.shortcut(true, false, true, false, true, 0))
        assertNull(PromptDelivery.shortcut(false, false, true, false, true, 0))
        assertNull(PromptDelivery.shortcut(true, true, false, false, false, 0))
        assertNull(PromptDelivery.shortcut(true, true, false, false, true, 1))
        assertNull(PromptDelivery.shortcut(false, true, false, false, true, 0))
    }

    @Test
    fun onlyWaitingInputHasDeliveryAndWithdrawalActions() {
        assertEquals(
            mutableListOf<String>("steer", "interrupt", "cancel"),
            PromptDelivery.actions("queue"),
        )
        assertEquals(
            mutableListOf<String>("queue", "interrupt", "cancel"),
            PromptDelivery.actions("steer"),
        )
        assertEquals(PromptDelivery.actions("steer"), PromptDelivery.actions("interrupting"))
        for (state in mutableListOf<String>("delivered", "cancelled")) assertTrue(
            PromptDelivery.actions(state).isEmpty()
        )
        assertTrue(PromptDelivery.canChange("preparing", true, "same", "same"))
        assertFalse(PromptDelivery.canChange("preparing", true, "changed", "same"))
        assertFalse(PromptDelivery.canChange("steer", true, "changed", "same"))
    }

    @Test
    fun idleActionsUseAnAtomicIdleGuardWithoutChangingNormalSend() {
        assertEquals(
            "/v1/commands/root/queued-prompt",
            PromptDelivery.target("/v1/commands/root/queued-prompt", "interrupt"),
        )
        assertEquals(
            "/v1/commands/root/idle/manual-prompt",
            PromptDelivery.target("/v1/commands/root/manual-prompt", "steer"),
        )
        assertEquals(
            "/v1/directs/chat/idle/prompt",
            PromptDelivery.target("/v1/directs/chat/prompt", "interrupt"),
        )
        assertEquals(
            "/v1/directs/chat/prompt",
            PromptDelivery.target("/v1/directs/chat/prompt", "queue"),
        )
        assertNull(PromptDelivery.target("/v1/tasks/intent/implementation-prompt", "steer"))
    }

    @Test
    fun repeatedKeyDownAndKeyUpNeverSubmitAgain() {
        assertEquals("queue", PromptDelivery.shortcut(false, false, false, false, true, 0))
        for (down in listOf(false, true)) {
            assertNull(PromptDelivery.shortcut(false, false, false, false, down, 1))
        }
        assertNull(PromptDelivery.shortcut(false, false, false, false, false, 0))
        assertEquals(
            "/v1/directs/chat/idle/prompt",
            PromptDelivery.target("/v1/directs/chat/prompt", "steer"),
        )
        assertNull(PromptDelivery.target(null, "queue"))
    }

    @Test
    fun intentInputsKeepTheirPathForEveryDeliveryMode() {
        for (delivery in listOf("queue", "steer", "interrupt")) {
            assertEquals(
                "/v1/tasks/intent/inputs",
                PromptDelivery.target("/v1/tasks/intent/inputs", delivery),
            )
        }
    }
}
