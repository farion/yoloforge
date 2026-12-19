package dev.yoloforge.mobile;

import org.junit.Test;
import static org.junit.Assert.*;

public class DoubleEscapeTest {
    @Test public void twoPressesInterruptOnce(){
        DoubleEscape keys=new DoubleEscape();
        assertFalse(keys.press("run",0));
        assertTrue(keys.armed("run",1500));
        assertTrue(keys.press("run",1999));
        assertFalse(keys.press("run",2100));
        assertTrue(keys.press("run",3900));
    }
    @Test public void timeoutResetAndExecutionChangeDoNotInterrupt(){
        DoubleEscape keys=new DoubleEscape();
        assertFalse(keys.press("run",0));
        assertFalse(keys.armed("run",2000));
        assertFalse(keys.press("run",2000));
        keys.reset();
        assertFalse(keys.press("run",1100));
        assertFalse(keys.press("other",1200));
        assertTrue(keys.press("other",1300));
    }
}
