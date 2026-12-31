package dev.yoloforge.mobile

/** Pixel geometry shared by the Compose drawing pass and database-free regression tests. */
internal object InfrastructureTopology {
    data class Card(val top: Float, val bottom: Float, val right: Float, val color: Int)

    data class Branch(val y: Float, val color: Int)

    data class Rail(
        val x: Float,
        val startY: Float,
        val color: Int,
        val endY: Float,
        val branches: List<Branch>,
    )

    fun route(cards: List<Card>, width: Float, pitch: Float): List<Rail> {
        if (cards.size < 2) return emptyList()
        val server = cards.first()
        val endpoints = cards.drop(1).map { Branch((it.top + it.bottom) / 2f, it.color) }
        val count =
            minOf(
                endpoints.size,
                maxOf(1, ((width - server.right) / pitch).toInt() - 1),
                maxOf(1, ((server.bottom - server.top) / pitch).toInt() - 1),
            )
        return (0 until count).map { index ->
            val branches =
                endpoints.subList(index, if (index == count - 1) endpoints.size else index + 1)
            Rail(
                server.right + (width - server.right) * (index + 1) / (count + 1),
                server.top + (server.bottom - server.top) * (index + 1) / (count + 1),
                if (branches.size == 1) branches.first().color else FactoryColors.MUTED,
                branches.last().y,
                branches,
            )
        }
    }

    /** Endpoint corners are not crossings; only strict interior intersections get bridges. */
    inline fun forEachCrossing(rails: List<Rail>, right: Float, y: Float, cross: (Float) -> Unit) {
        for (rail in rails) {
            if (rail.x >= right) break
            if (y > rail.startY && y < rail.endY) cross(rail.x)
        }
    }
}
