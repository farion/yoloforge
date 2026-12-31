package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class OverviewLaneCardsTest {
    @Test
    fun emptyAndFullLanesDoNotOfferAnAction() {
        for (expanded in listOf(false, true)) {
            val empty = OverviewLaneCards(0, expanded)
            assertTrue(empty.visibleIndices.isEmpty())
            assertEquals(0, empty.hiddenCount)
            assertFalse(empty.canCollapse)
            val full = OverviewLaneCards(20, expanded)
            assertEquals(0..19, full.visibleIndices)
            assertEquals(0, full.hiddenCount)
            assertFalse(full.canCollapse)
        }
    }

    @Test
    fun expansionKeepsCardOrderAndMakesAllHiddenCardsVisible() {
        val collapsed = OverviewLaneCards(23, false)
        assertEquals(0..19, collapsed.visibleIndices)
        assertEquals(3, collapsed.hiddenCount)
        assertFalse(collapsed.canCollapse)
        val expanded = OverviewLaneCards(23, true)
        assertEquals(0..22, expanded.visibleIndices)
        assertEquals(0, expanded.hiddenCount)
        assertTrue(expanded.canCollapse)
    }
}
