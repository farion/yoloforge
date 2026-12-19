package dev.yoloforge.mobile;

import org.junit.Test;
import static org.junit.Assert.assertEquals;

public final class FactoryStyleTest {
    @Test public void allPillColorsMatchTheOpaqueLightDesktopPalette() {
        int[][] palette={
            {FactoryStyle.GREEN,0xff3b7766},
            {FactoryStyle.BLUE,0xff295a91},
            {FactoryStyle.PURPLE,0xff625c93},
            {FactoryStyle.AMBER,0xff7f714f},
            {FactoryStyle.RED,0xff815059},
            {FactoryStyle.MUTED,0xff5f6d7f},
        };
        for(int[] entry:palette)assertEquals(entry[1],FactoryStyle.pillFill(entry[0]));
    }
}
