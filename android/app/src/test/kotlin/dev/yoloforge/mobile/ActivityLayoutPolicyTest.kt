package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class ActivityLayoutPolicyTest {
    @Test
    fun screensSelectTheirOwnSkeletonInsteadOfGenericRows() {
        for ((title, kind) in
            listOf(
                "Agenten" to ContentSkeleton.Kind.AGENTS,
                "Intents" to ContentSkeleton.Kind.INTENTS,
                "Chats" to ContentSkeleton.Kind.CHATS,
                "Overview" to ContentSkeleton.Kind.OVERVIEW,
                "Infrastructure" to ContentSkeleton.Kind.INFRASTRUCTURE,
                "Projekteinstellungen" to ContentSkeleton.Kind.FORM,
                "Synchronisierung" to ContentSkeleton.Kind.CARDS,
                "OpenCode" to ContentSkeleton.Kind.HISTORY,
                "Intent" to ContentSkeleton.Kind.HISTORY,
                "Archiv" to ContentSkeleton.Kind.HISTORY,
                "Log" to ContentSkeleton.Kind.HISTORY,
                "Releases" to ContentSkeleton.Kind.ROWS,
                "Projekte" to ContentSkeleton.Kind.ROWS,
            )) assertEquals(title, kind, contentSkeletonKind(title))
    }

    @Test
    fun agentSkeletonUsesTitleStatusAndDescriptionCards() {
        val shapes = SkeletonGeometry.layout(ContentSkeleton.Kind.AGENTS, 360f, 600f)
        assertEquals(5, shapes.count { it.panel })
        val first = shapes.take(5)
        assertTrue(first[0].panel)
        assertEquals(18f, first[1].height, 0f)
        assertTrue(first[2].y < first[3].y)
        assertEquals(9f, first[3].radius, 0f)
        assertTrue(first[3].y + first[3].height < first[4].y)
        assertTrue(first[4].y + first[4].height < first[0].y + first[0].height)
    }

    @Test
    fun headerActionsPreserveScreenSpecificNavigationAndRefreshRules() {
        assertEquals(
            ActivityHeaderActions(false, false, false),
            ActivityHeaderActions.forScreen("Anmeldung", true, true, false),
        )
        assertEquals(
            ActivityHeaderActions(true, false, false),
            ActivityHeaderActions.forScreen("Verbinden", false, false, false),
        )
        assertEquals(
            ActivityHeaderActions(false, false, true),
            ActivityHeaderActions.forScreen("Overview", false, false, false),
        )
        assertEquals(
            ActivityHeaderActions(true, true, true),
            ActivityHeaderActions.forScreen("Chats", true, true, false),
        )
        assertFalse(ActivityHeaderActions.forScreen("Chats", true, false, false).createChat)
        assertTrue(ActivityHeaderActions.forScreen("Synchronisierung", true, true, false).refresh)
        assertFalse(ActivityHeaderActions.forScreen("Synchronisierung", true, true, true).refresh)
    }

    @Test
    fun imageLimitsPreserveAcceptedTypesCountAndAggregateByteBoundary() {
        for (mime in
            listOf("image/png", "image/jpeg", "image/gif", "image/webp")) AttachmentImageLimits
            .validate(3, mime)
        assertThrows(IllegalStateException::class.java) {
            AttachmentImageLimits.validate(4, "image/png")
        }
        for (mime in listOf(null, "image/svg+xml", "image/avif", "text/plain")) assertThrows(
            IllegalStateException::class.java
        ) {
            AttachmentImageLimits.validate(0, mime)
        }
        AttachmentImageLimits.validateTotal(4L * 1024 * 1024)
        assertThrows(IllegalStateException::class.java) {
            AttachmentImageLimits.validateTotal(4L * 1024 * 1024 + 1)
        }
        assertThrows(IllegalStateException::class.java) {
            AttachmentImageLimits.validateTotal(Long.MAX_VALUE)
        }
    }

    @Test
    fun imageCountIsRejectedBeforeTypeValidation() {
        val failure =
            assertThrows(IllegalStateException::class.java) {
                AttachmentImageLimits.validate(4, null)
            }
        assertEquals("Maximal vier Bilder", failure.message)
    }

    @Test
    fun listPlaceholdersRetainTheirOwnCardAndHistoryGeometry() {
        val intents = SkeletonGeometry.layout(ContentSkeleton.Kind.INTENTS, 360f, 600f)
        assertEquals(5, intents.count { it.panel })
        assertEquals(25, intents.count { it.width == it.height && it.radius == it.width / 2 })
        val chats = SkeletonGeometry.layout(ContentSkeleton.Kind.CHATS, 360f, 600f)
        assertEquals(10, chats.count { it.radius == 9f })
    }

    @Test
    fun historyMimicsPromptsToolsAndProseAcrossTheViewport() {
        for (width in listOf(96f, 360f, 1000f)) {
            val shapes = SkeletonGeometry.layout(ContentSkeleton.Kind.HISTORY, width, 900f)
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
        assertTrue(SkeletonGeometry.layout(ContentSkeleton.Kind.HISTORY, 360f, 20f).isEmpty())
    }

    @Test
    fun overviewAndInfrastructureStackOnPhonesAndKeepLanesOnWideScreens() {
        for ((kind, lanes) in
            listOf(ContentSkeleton.Kind.OVERVIEW to 4, ContentSkeleton.Kind.INFRASTRUCTURE to 3)) {
            val narrow = SkeletonGeometry.layout(kind, 360f, 1000f).filter { it.panel }
            val wide = SkeletonGeometry.layout(kind, 1000f, 1000f).filter { it.panel }
            assertEquals(1, narrow.map { it.x }.distinct().size)
            assertEquals(lanes, wide.map { it.x }.distinct().size)
            assertEquals(narrow.size, wide.size)
        }
    }

    @Test
    fun narrowAndEmptySurfacesNeverProduceNegativeShapeSizes() {
        for (kind in ContentSkeleton.Kind.entries) for (width in listOf(0f, 20f, 360f, 1000f)) {
            val shapes = SkeletonGeometry.layout(kind, width, 400f)
            assertTrue(
                "$kind/$width",
                shapes.all { it.width >= 0 && it.height >= 0 && it.radius >= 0 },
            )
        }
        assertTrue(SkeletonGeometry.layout(ContentSkeleton.Kind.ROWS, 360f, 20f).isEmpty())
    }

    @Test
    fun everyWideLaneKeepsItsHeaderAndCardSeparatedByAnEmptyGap() {
        for ((kind, lanes) in
            listOf(ContentSkeleton.Kind.OVERVIEW to 4, ContentSkeleton.Kind.INFRASTRUCTURE to 3)) {
            val shapes = SkeletonGeometry.layout(kind, 1000f, 400f)
            val columnWidth = (1000f - 32 - 16 * (lanes - 1)) / lanes
            fun at(x: Float, y: Float) =
                shapes.lastOrNull {
                    x >= it.x && x <= it.x + it.width && y >= it.y && y <= it.y + it.height
                }
            repeat(lanes) { lane ->
                val x = 16 + lane * (columnWidth + 16)
                val cardTop = if (kind == ContentSkeleton.Kind.OVERVIEW) 88f else 62f
                assertNotNull(at(x + columnWidth / 2, 30f))
                assertEquals(true, at(x + 8, cardTop + 32)?.panel)
                assertNull(at(x + columnWidth / 2, cardTop - 6))
            }
        }
    }
}
