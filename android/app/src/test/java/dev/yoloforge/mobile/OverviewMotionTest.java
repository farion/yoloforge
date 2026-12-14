package dev.yoloforge.mobile;

import org.junit.Test;
import java.util.Map;
import static org.junit.Assert.assertArrayEquals;

public class OverviewMotionTest {
    @Test public void phaseChangeReflowsBothLanesButNotUnrelatedLanes() {
        var before = Map.of(
            "moving", new OverviewMotion.Position(0, 0, 100),
            "source", new OverviewMotion.Position(0, 0, 200),
            "destination", new OverviewMotion.Position(1, 400, 100),
            "other", new OverviewMotion.Position(2, 800, 100));
        var after = Map.of(
            "moving", new OverviewMotion.Position(1, 400, 100),
            "source", new OverviewMotion.Position(0, 0, 100),
            "destination", new OverviewMotion.Position(1, 400, 200),
            "other", new OverviewMotion.Position(2, 800, 200));
        assertArrayEquals(new boolean[]{true, true, false, false}, OverviewMotion.changedLanes(before, after, 4));
        assertArrayEquals(new boolean[4], OverviewMotion.changedLanes(Map.of(), after, 4));
        assertArrayEquals(new boolean[4], OverviewMotion.changedLanes(
            Map.of("source", before.get("source"), "removed", before.get("moving")), after, 4));
    }
}
