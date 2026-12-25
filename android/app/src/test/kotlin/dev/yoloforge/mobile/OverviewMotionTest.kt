package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test


class OverviewMotionTest {
    @Test
    fun phaseChangeReflowsBothLanesButNotUnrelatedLanes() {
        val before = mutableMapOf("moving" to 0, "source" to 0, "destination" to 1, "other" to 2)
        val after = mutableMapOf("moving" to 1, "source" to 0, "destination" to 1, "other" to 2)
        assertArrayEquals(
            booleanArrayOf(true, true, false, false),
            OverviewMotion.changedLanes(before, after, 4)
        )
        assertArrayEquals(
            BooleanArray(4),
            OverviewMotion.changedLanes(mutableMapOf(), after, 4)
        )
        assertArrayEquals(
            booleanArrayOf(true, false, false, false), OverviewMotion.changedLanes(
                mutableMapOf("source" to 0, "removed" to 0), after, 4
            )
        )
    }

    @Test
    fun closureReflowsOnlyTheLaneThatLostItsCard() {
        assertArrayEquals(
            booleanArrayOf(false, false, false, true),
            OverviewMotion.changedLanes(
                mutableMapOf("closed" to 3, "neighbor" to 3, "working" to 1),
                mutableMapOf("neighbor" to 3, "working" to 1), 4
            )
        )
        assertArrayEquals(
            booleanArrayOf(false, false, false, true),
            OverviewMotion.changedLanes(mutableMapOf("closed" to 3), mutableMapOf(), 4)
        )
    }
}
