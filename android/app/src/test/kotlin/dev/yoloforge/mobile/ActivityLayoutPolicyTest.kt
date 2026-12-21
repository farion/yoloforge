package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class ActivityLayoutPolicyTest {
    @Test fun headerActionsPreserveScreenSpecificNavigationAndRefreshRules() {
        assertEquals(ActivityHeaderActions(false, false, false), ActivityHeaderActions.forScreen("Anmeldung", true, true, false))
        assertEquals(ActivityHeaderActions(true, false, false), ActivityHeaderActions.forScreen("Verbinden", false, false, false))
        assertEquals(ActivityHeaderActions(false, false, true), ActivityHeaderActions.forScreen("Overview", false, false, false))
        assertEquals(ActivityHeaderActions(true, true, true), ActivityHeaderActions.forScreen("Chats", true, true, false))
        assertFalse(ActivityHeaderActions.forScreen("Chats", true, false, false).createChat)
        assertTrue(ActivityHeaderActions.forScreen("Synchronisierung", true, true, false).refresh)
        assertFalse(ActivityHeaderActions.forScreen("Synchronisierung", true, true, true).refresh)
    }

    @Test fun imageLimitsPreserveAcceptedTypesCountAndAggregateByteBoundary() {
        for (mime in listOf("image/png", "image/jpeg", "image/gif", "image/webp")) AttachmentImageLimits.validate(3, mime)
        assertThrows(IllegalStateException::class.java) { AttachmentImageLimits.validate(4, "image/png") }
        for (mime in listOf(null, "image/svg+xml", "image/avif", "text/plain"))
            assertThrows(IllegalStateException::class.java) { AttachmentImageLimits.validate(0, mime) }
        AttachmentImageLimits.validateTotal(4L * 1024 * 1024)
        assertThrows(IllegalStateException::class.java) { AttachmentImageLimits.validateTotal(4L * 1024 * 1024 + 1) }
        assertThrows(IllegalStateException::class.java) { AttachmentImageLimits.validateTotal(Long.MAX_VALUE) }
    }

    @Test fun imageCountIsRejectedBeforeTypeValidation() {
        val failure = assertThrows(IllegalStateException::class.java) { AttachmentImageLimits.validate(4, null) }
        assertEquals("Maximal vier Bilder", failure.message)
    }

    @Test fun listPlaceholdersRetainTheirOwnCardAndHistoryGeometry() {
        val history = SkeletonGeometry.layout(ContentSkeleton.Kind.HISTORY, 360f, 150f)
        assertEquals(5, history.size)
        assertTrue(history.all { it.height == 10f && !it.panel })
        val intents = SkeletonGeometry.layout(ContentSkeleton.Kind.INTENTS, 360f, 600f)
        assertEquals(5, intents.count { it.panel })
        assertEquals(25, intents.count { it.width == it.height && it.radius == it.width / 2 })
        val chats = SkeletonGeometry.layout(ContentSkeleton.Kind.CHATS, 360f, 600f)
        assertEquals(10, chats.count { it.radius == 9f })
    }

    @Test fun overviewAndInfrastructureStackOnPhonesAndKeepLanesOnWideScreens() {
        for ((kind, lanes) in listOf(ContentSkeleton.Kind.OVERVIEW to 4, ContentSkeleton.Kind.INFRASTRUCTURE to 3)) {
            val narrow = SkeletonGeometry.layout(kind, 360f, 1000f).filter { it.panel }
            val wide = SkeletonGeometry.layout(kind, 1000f, 1000f).filter { it.panel }
            assertEquals(1, narrow.map { it.x }.distinct().size)
            assertEquals(lanes, wide.map { it.x }.distinct().size)
            assertEquals(narrow.size, wide.size)
        }
    }

    @Test fun narrowAndEmptySurfacesNeverProduceNegativeShapeSizes() {
        for (kind in ContentSkeleton.Kind.entries) for (width in listOf(0f, 20f, 360f, 1000f)) {
            val shapes = SkeletonGeometry.layout(kind, width, 400f)
            assertTrue("$kind/$width", shapes.all { it.width >= 0 && it.height >= 0 && it.radius >= 0 })
        }
        assertTrue(SkeletonGeometry.layout(ContentSkeleton.Kind.ROWS, 360f, 20f).isEmpty())
    }

    @Test fun everyWideLaneKeepsItsHeaderAndCardSeparatedByAnEmptyGap() {
        for ((kind, lanes) in listOf(ContentSkeleton.Kind.OVERVIEW to 4, ContentSkeleton.Kind.INFRASTRUCTURE to 3)) {
            val shapes = SkeletonGeometry.layout(kind, 1000f, 400f)
            val columnWidth = (1000f - 32 - 16 * (lanes - 1)) / lanes
            fun at(x: Float, y: Float) = shapes.lastOrNull {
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
