package dev.yoloforge.mobile;

import org.junit.Test;
import static org.junit.Assert.*;

public class DoubleEscapeTest {
    @Test public void twoPressesInterruptOnce(){
        DoubleEscape keys=new DoubleEscape();
        assertFalse(keys.press("run",0));
        assertTrue(keys.press("run",1000));
        assertFalse(keys.press("run",1100));
    }
    @Test public void timeoutResetAndExecutionChangeDoNotInterrupt(){
        DoubleEscape keys=new DoubleEscape();
        assertFalse(keys.press("run",0));
        assertFalse(keys.press("run",1001));
        keys.reset();
        assertFalse(keys.press("run",1100));
        assertFalse(keys.press("other",1200));
        assertTrue(keys.press("other",1300));
    }
}
