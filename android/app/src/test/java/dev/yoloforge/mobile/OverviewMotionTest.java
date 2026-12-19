package dev.yoloforge.mobile;

import org.junit.Test;
import java.util.Map;
import static org.junit.Assert.assertArrayEquals;

public class OverviewMotionTest {
    @Test public void phaseChangeReflowsBothLanesButNotUnrelatedLanes() {
        var before = Map.of("moving", 0, "source", 0, "destination", 1, "other", 2);
        var after = Map.of("moving", 1, "source", 0, "destination", 1, "other", 2);
        assertArrayEquals(new boolean[]{true, true, false, false}, OverviewMotion.changedLanes(before, after, 4));
        assertArrayEquals(new boolean[4], OverviewMotion.changedLanes(Map.of(), after, 4));
        assertArrayEquals(new boolean[]{true, false, false, false}, OverviewMotion.changedLanes(
            Map.of("source", 0, "removed", 0), after, 4));
    }

    @Test public void closureReflowsOnlyTheLaneThatLostItsCard() {
        assertArrayEquals(new boolean[]{false, false, false, true},
            OverviewMotion.changedLanes(
                Map.of("closed", 3, "neighbor", 3, "working", 1),
                Map.of("neighbor", 3, "working", 1), 4));
        assertArrayEquals(new boolean[]{false, false, false, true},
            OverviewMotion.changedLanes(Map.of("closed", 3), Map.of(), 4));
    }
}
