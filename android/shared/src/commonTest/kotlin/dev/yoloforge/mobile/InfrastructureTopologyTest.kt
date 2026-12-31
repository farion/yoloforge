package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class InfrastructureTopologyTest {
    @Test
    fun noWiresAreInventedWithoutAnEndpoint() {
        assertTrue(InfrastructureTopology.route(emptyList(), 320f, 13f).isEmpty())
        assertTrue(InfrastructureTopology.route(listOf(card(0f, 100f)), 320f, 13f).isEmpty())
    }

    @Test
    fun narrowAndWideLayoutsKeepDistinctRailsAndExactEndpointColors() {
        for (width in listOf(320f, 680f)) {
            val right = (width.toInt() * 2 / 3).toFloat()
            val cards =
                listOf(
                    card(20f, 140f, right),
                    card(180f, 300f, right, FactoryColors.GREEN),
                    card(340f, 460f, right, FactoryColors.RED),
                )
            val rails = InfrastructureTopology.route(cards, width, 13f)
            assertEquals(2, rails.size)
            assertEquals(right + (width - right) / 3f, rails[0].x, 0.001f)
            assertEquals(60f, rails[0].startY, 0.001f)
            assertEquals(100f, rails[1].startY, 0.001f)
            assertEquals(240f, rails[0].endY, 0.001f)
            assertEquals(400f, rails[1].endY, 0.001f)
            assertEquals(FactoryColors.GREEN, rails[0].color)
            assertEquals(FactoryColors.RED, rails[1].color)
            fun crossings(right: Float, y: Float): List<Float> = buildList {
                InfrastructureTopology.forEachCrossing(rails, right, y) { add(it) }
            }
            assertEquals(listOf(rails[0].x), crossings(rails[1].x, rails[1].startY))
            assertTrue(crossings(rails[0].x, rails[0].startY).isEmpty())
            assertTrue(crossings(rails[1].x, rails[0].endY).isEmpty())
        }
    }

    @Test
    fun excessEndpointsAreBundledOnlyOnTheOutermostRail() {
        val cards =
            listOf(card(0f, 40f, 200f)) + (1..5).map { card(it * 80f, it * 80f + 40f, 200f, it) }
        val rails = InfrastructureTopology.route(cards, 240f, 13f)
        assertEquals(2, rails.size)
        assertEquals(1, rails.first().branches.size)
        assertEquals(4, rails.last().branches.size)
        assertEquals(FactoryColors.MUTED, rails.last().color)
        assertEquals(5, rails.flatMap { it.branches }.size)
    }

    private fun card(
        top: Float,
        bottom: Float,
        right: Float = 200f,
        color: Int = FactoryColors.BLUE,
    ) = InfrastructureTopology.Card(top, bottom, right, color)
}
