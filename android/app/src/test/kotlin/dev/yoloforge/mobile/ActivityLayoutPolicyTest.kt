package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class ActivityLayoutPolicyTest {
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
        AttachmentImageLimits.validateTotal(4L * 1024 * 1024 + 1)
        AttachmentImageLimits.validateTotal(32L * 1024 * 1024)
        val failure =
            assertThrows(IllegalStateException::class.java) {
                AttachmentImageLimits.validateTotal(32L * 1024 * 1024 + 1)
            }
        assertTrue(failure.message!!.contains("33554433 Bytes"))
        assertTrue(failure.message!!.contains("33554432 Bytes (32 MiB)"))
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
}
