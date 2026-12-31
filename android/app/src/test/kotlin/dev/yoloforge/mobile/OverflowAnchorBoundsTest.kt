package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class OverflowAnchorBoundsTest {
    @Test
    fun leftAlignedMenusUseTheActualComposedSelectionRatherThanTheWholeHost() {
        for (width in listOf(240, 320, 600)) {
            val bounds = OverflowAnchorBounds(8, 8, width / 2, 72)
            val offset = bounds.offsets(width, 80, false, 3)
            assertEquals(8, offset.first)
            assertEquals(-11, offset.second)
            assertEquals(bounds.bottom, 80 + offset.second + 3)
        }
    }

    @Test
    fun rightAlignedAndRtlSelectionsKeepTheirPhysicalRightEdge() {
        for (width in listOf(240, 320, 600)) {
            val bounds = OverflowAnchorBounds(width / 2, 8, width - 8, 72)
            val offset = bounds.offsets(width, 80, true, 3)
            assertEquals(-8, offset.first)
            assertEquals(bounds.right, width + offset.first)
            assertEquals(bounds.bottom, 80 + offset.second + 3)
        }
    }
}
