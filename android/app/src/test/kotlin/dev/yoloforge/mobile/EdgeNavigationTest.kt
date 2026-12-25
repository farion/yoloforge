package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test


class EdgeNavigationTest {
    @Test
    fun opensOnceForHorizontalSwipeFromLeftEdge() {
        val gesture = EdgeNavigation()
        gesture.start(12f, 100f, 24f)
        assertFalse(gesture.move(40f, 102f, 48f))
        assertTrue(gesture.move(70f, 104f, 48f))
        assertFalse(gesture.move(120f, 104f, 48f))
    }

    @Test
    fun ignoresContentSwipesAndVerticalScrolling() {
        val gesture = EdgeNavigation()
        gesture.start(25f, 100f, 24f)
        assertFalse(gesture.move(120f, 100f, 48f))
        gesture.start(12f, 100f, 24f)
        assertFalse(gesture.move(20f, 170f, 48f))
        assertFalse(gesture.move(120f, 170f, 48f))
    }

    @Test
    fun cancellationAndMultitouchCannotOpenMenu() {
        val gesture = EdgeNavigation()
        gesture.start(0f, 100f, 24f)
        gesture.cancel()
        assertFalse(gesture.move(120f, 100f, 48f))
        gesture.start(0f, 100f, 24f)
        assertFalse(gesture.move(-50f, 100f, 48f))
        assertFalse(gesture.move(120f, 100f, 48f))
    }
}

