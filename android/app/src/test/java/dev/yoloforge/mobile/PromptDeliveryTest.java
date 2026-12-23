package dev.yoloforge.mobile;

import org.junit.Test;
import static org.junit.Assert.*;

public final class PromptDeliveryTest {
    @Test public void intentDefaultsToNextModelStepButChatKeepsQueue(){
        for(String mode:java.util.List.of("queue","steer","interrupt","cancel")){
            assertEquals(mode,PromptDelivery.effective(mode,false));
            assertEquals(mode.equals("queue")?"steer":mode,PromptDelivery.effective(mode,true));
        }
    }
    @Test public void terminalDeliveryNeverRestoresAProvisionalPromptOutsideTheHistoryWindow(){
        for(String state:java.util.List.of("delivered","cancelled"))
            assertTrue(PromptDelivery.isTerminal(state));
        for(String state:java.util.List.of("preparing","queue","steer","interrupting"))
            assertFalse(PromptDelivery.isTerminal(state));
    }
    @Test public void normalSendNeverInheritsThePreviousShortcut(){
        assertEquals("steer",PromptDelivery.shortcut(true,false,false,false,true,0));
        assertEquals("interrupt",PromptDelivery.shortcut(true,true,false,false,true,0));
        assertEquals("queue",PromptDelivery.shortcut(false,false,false,false,true,0));
    }
    @Test public void newlineReleaseAndRepeatNeverDeliverTwice(){
        assertNull(PromptDelivery.shortcut(true,false,true,false,true,0));
        assertNull(PromptDelivery.shortcut(false,false,true,false,true,0));
        assertNull(PromptDelivery.shortcut(true,true,false,false,false,0));
        assertNull(PromptDelivery.shortcut(true,true,false,false,true,1));
        assertNull(PromptDelivery.shortcut(false,true,false,false,true,0));
    }
    @Test public void onlyWaitingInputHasDeliveryAndWithdrawalActions(){
        assertEquals(java.util.List.of("steer","interrupt","cancel"),PromptDelivery.actions("queue"));
        assertEquals(java.util.List.of("queue","interrupt","cancel"),PromptDelivery.actions("steer"));
        assertEquals(PromptDelivery.actions("steer"),PromptDelivery.actions("interrupting"));
        for(String state:java.util.List.of("delivered","cancelled"))
            assertTrue(PromptDelivery.actions(state).isEmpty());
        assertTrue(PromptDelivery.canChange("preparing",true,"same","same"));
        assertFalse(PromptDelivery.canChange("preparing",true,"changed","same"));
        assertFalse(PromptDelivery.canChange("steer",true,"changed","same"));
    }
    @Test public void idleActionsUseAnAtomicIdleGuardWithoutChangingNormalSend(){
        assertEquals("/v1/commands/root/queued-prompt",PromptDelivery.target("/v1/commands/root/queued-prompt","interrupt"));
        assertEquals("/v1/commands/root/idle/manual-prompt",PromptDelivery.target("/v1/commands/root/manual-prompt","steer"));
        assertEquals("/v1/directs/chat/idle/prompt",PromptDelivery.target("/v1/directs/chat/prompt","interrupt"));
        assertEquals("/v1/directs/chat/prompt",PromptDelivery.target("/v1/directs/chat/prompt","queue"));
        assertNull(PromptDelivery.target("/v1/tasks/intent/implementation-prompt","steer"));
    }
}
