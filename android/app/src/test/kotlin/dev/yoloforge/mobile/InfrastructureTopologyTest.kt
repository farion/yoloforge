package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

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
                    card(180f, 300f, right, FactoryStyle.GREEN),
                    card(340f, 460f, right, FactoryStyle.RED),
                )
            val rails = InfrastructureTopology.route(cards, width, 13f)
            assertEquals(2, rails.size)
            assertEquals(right + (width - right) / 3f, rails[0].x, 0.001f)
            assertEquals(60f, rails[0].startY, 0.001f)
            assertEquals(100f, rails[1].startY, 0.001f)
            assertEquals(240f, rails[0].endY, 0.001f)
            assertEquals(400f, rails[1].endY, 0.001f)
            assertEquals(FactoryStyle.GREEN, rails[0].color)
            assertEquals(FactoryStyle.RED, rails[1].color)
            assertEquals(
                listOf(rails[0].x),
                InfrastructureTopology.crossings(rails, rails[1].x, rails[1].startY),
            )
            assertTrue(
                InfrastructureTopology.crossings(rails, rails[0].x, rails[0].startY).isEmpty()
            )
            assertTrue(InfrastructureTopology.crossings(rails, rails[1].x, rails[0].endY).isEmpty())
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
        assertEquals(FactoryStyle.MUTED, rails.last().color)
        assertEquals(5, rails.flatMap { it.branches }.size)
    }

    private fun card(
        top: Float,
        bottom: Float,
        right: Float = 200f,
        color: Int = FactoryStyle.BLUE,
    ) = InfrastructureTopology.Card(top, bottom, right, color)
}
