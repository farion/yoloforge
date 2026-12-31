package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class SkeletonGeometryTest {
    @Test
    fun screensSelectTheirOwnSkeletonInsteadOfGenericRows() {
        for ((title, kind) in
            listOf(
                "Agenten" to SkeletonKind.AGENTS,
                "Intents" to SkeletonKind.INTENTS,
                "Chats" to SkeletonKind.CHATS,
                "Overview" to SkeletonKind.OVERVIEW,
                "Projektaktivität" to SkeletonKind.OVERVIEW,
                "Infrastructure" to SkeletonKind.INFRASTRUCTURE,
                "Projekteinstellungen" to SkeletonKind.FORM,
                "Synchronisierung" to SkeletonKind.CARDS,
                "OpenCode" to SkeletonKind.HISTORY,
                "Intent" to SkeletonKind.HISTORY,
                "Archiv" to SkeletonKind.HISTORY,
                "Log" to SkeletonKind.HISTORY,
                "Releases" to SkeletonKind.ROWS,
                "Projekte" to SkeletonKind.ROWS,
            )) assertEquals(kind, contentSkeletonKind(title), title)
        assertEquals(SkeletonKind.ROWS, contentSkeletonKind(null))
    }

    @Test
    fun rowsFormsAndCardsOnlyStartVisibleItemsAndStopAfterFive() {
        val rows = SkeletonGeometry.layout(SkeletonKind.ROWS, 160f, 84f)
        assertEquals(
            listOf(SkeletonShape(16f, 24f, 87.04f, 10f), SkeletonShape(16f, 46f, 38.4f, 10f)),
            rows,
        )
        val form = SkeletonGeometry.layout(SkeletonKind.FORM, 232f, 105f)
        assertEquals(listOf(24f, 46f, 108f, 130f), form.map { it.y })
        assertEquals(32f, form.last().height)
        val cards = SkeletonGeometry.layout(SkeletonKind.CARDS, 232f, 1200f)
        assertEquals(listOf(20f, 132f, 244f, 356f, 468f), cards.filter { it.panel }.map { it.y })
        assertEquals(SkeletonShape(16f, 20f, 200f, 96f, 8f, true), cards.first())
    }

    @Test
    fun agentSkeletonUsesTitleStatusAndDescriptionCards() {
        val shapes = SkeletonGeometry.layout(SkeletonKind.AGENTS, 360f, 600f)
        assertEquals(5, shapes.count { it.panel })
        val first = shapes.take(5)
        assertTrue(first[0].panel)
        assertEquals(18f, first[1].height)
        assertTrue(first[2].y < first[3].y)
        assertEquals(9f, first[3].radius)
        assertTrue(first[3].y + first[3].height < first[4].y)
        assertTrue(first[4].y + first[4].height < first[0].y + first[0].height)
    }

    @Test
    fun listPlaceholdersRetainTheirOwnCardAndHistoryGeometry() {
        val intents = SkeletonGeometry.layout(SkeletonKind.INTENTS, 360f, 600f)
        assertEquals(5, intents.count { it.panel })
        assertEquals(25, intents.count { it.width == it.height && it.radius == it.width / 2 })
        val chats = SkeletonGeometry.layout(SkeletonKind.CHATS, 360f, 600f)
        assertEquals(10, chats.count { it.radius == 9f })
    }

    @Test
    fun historyMimicsPromptsToolsAndProseAcrossTheViewport() {
        for (width in listOf(96f, 360f, 1000f)) {
            val shapes = SkeletonGeometry.layout(SkeletonKind.HISTORY, width, 900f)
            val panels = shapes.filter { it.panel }
            assertEquals(listOf(8f, 208f, 496f, 644f, 844f), panels.map { it.y })
            assertTrue(panels.all { it.x == 10f && it.width == width - 20 })
            assertTrue(shapes.count { !it.panel && it.height == 10f } > 20)
            assertTrue(shapes.any { !it.panel && it.width == 6f && it.height == 100f })
            assertTrue(
                shapes.all {
                    it.x >= 10 && it.x + it.width <= width - 10 && it.y + it.height <= 884
                }
            )
            val prose = shapes.filter { !it.panel && it.y in 364f..444f }
            assertEquals(5, prose.size)
            assertTrue(prose.map { it.width }.distinct().size > 3)
        }
        assertTrue(SkeletonGeometry.layout(SkeletonKind.HISTORY, 360f, 20f).isEmpty())
    }

    @Test
    fun overviewAndInfrastructureStackOnPhonesAndKeepLanesOnWideScreens() {
        for ((kind, lanes) in
            listOf(SkeletonKind.OVERVIEW to 4, SkeletonKind.INFRASTRUCTURE to 3)) {
            val narrow = SkeletonGeometry.layout(kind, 599f, 1000f).filter { it.panel }
            val wide = SkeletonGeometry.layout(kind, 600f, 1000f).filter { it.panel }
            assertEquals(1, narrow.map { it.x }.distinct().size)
            assertEquals(lanes, wide.map { it.x }.distinct().size)
            assertEquals(narrow.size, wide.size)
        }
    }

    @Test
    fun narrowAndEmptySurfacesNeverProduceNegativeShapeSizes() {
        for (kind in SkeletonKind.entries) for (width in listOf(0f, 20f, 360f, 1000f)) {
            val shapes = SkeletonGeometry.layout(kind, width, 400f)
            assertTrue(
                shapes.all { it.width >= 0 && it.height >= 0 && it.radius >= 0 },
                "$kind/$width",
            )
        }
        assertTrue(SkeletonGeometry.layout(SkeletonKind.ROWS, 360f, 20f).isEmpty())
    }

    @Test
    fun everyWideLaneKeepsItsHeaderAndCardSeparatedByAnEmptyGap() {
        for ((kind, lanes) in
            listOf(SkeletonKind.OVERVIEW to 4, SkeletonKind.INFRASTRUCTURE to 3)) {
            val shapes = SkeletonGeometry.layout(kind, 1000f, 400f)
            val columnWidth = (1000f - 32 - 16 * (lanes - 1)) / lanes
            fun at(x: Float, y: Float) =
                shapes.lastOrNull {
                    x >= it.x && x <= it.x + it.width && y >= it.y && y <= it.y + it.height
                }
            repeat(lanes) { lane ->
                val x = 16 + lane * (columnWidth + 16)
                val cardTop = if (kind == SkeletonKind.OVERVIEW) 88f else 62f
                assertNotNull(at(x + columnWidth / 2, 30f))
                assertEquals(true, at(x + 8, cardTop + 32)?.panel)
                assertNull(at(x + columnWidth / 2, cardTop - 6))
            }
        }
    }

    @Test
    fun historyFillsTheTranscriptViewportWithinItsInsets() {
        val shapes = SkeletonGeometry.layout(SkeletonKind.HISTORY, 480f, 620f)
        assertTrue(
            shapes.all {
                it.x >= 10f && it.x + it.width <= 470f && it.y >= 8f && it.y + it.height <= 604f
            }
        )
        assertTrue(shapes.any { it.y > 144f })
    }
}
