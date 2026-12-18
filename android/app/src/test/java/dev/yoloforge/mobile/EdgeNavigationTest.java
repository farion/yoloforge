package dev.yoloforge.mobile;

import org.junit.Test;
import static org.junit.Assert.*;

public class EdgeNavigationTest {
    @Test public void opensOnceForHorizontalSwipeFromLeftEdge(){
        EdgeNavigation gesture=new EdgeNavigation();
        gesture.start(12,100,24);
        assertFalse(gesture.move(40,102,48));
        assertTrue(gesture.move(70,104,48));
        assertFalse(gesture.move(120,104,48));
    }
    @Test public void ignoresContentSwipesAndVerticalScrolling(){
        EdgeNavigation gesture=new EdgeNavigation();
        gesture.start(25,100,24);
        assertFalse(gesture.move(120,100,48));
        gesture.start(12,100,24);
        assertFalse(gesture.move(20,170,48));
        assertFalse(gesture.move(120,170,48));
    }
    @Test public void cancellationAndMultitouchCannotOpenMenu(){
        EdgeNavigation gesture=new EdgeNavigation();
        gesture.start(0,100,24);gesture.cancel();
        assertFalse(gesture.move(120,100,48));
        gesture.start(0,100,24);
        assertFalse(gesture.move(-50,100,48));
        assertFalse(gesture.move(120,100,48));
    }
}
