package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class ThumbnailSamplingTest {
    @Test
    fun invalidDimensionsAndTargetsNeverReachPixelDecode() {
        for ((width, height) in listOf(0 to 1, 1 to 0, -1 to 100, 100 to -1)) {
            assertNull("$width x $height", ThumbnailSampling.sample(width, height, 80))
        }
        assertNull(ThumbnailSampling.sample(100, 100, 0))
        assertNull(ThumbnailSampling.sample(100, 100, -1))
    }

    @Test
    fun powerOfTwoSamplingKeepsTheOriginalDoubleTargetBudgetAndIntegerBoundary() {
        assertEquals(1, ThumbnailSampling.sample(160, 80, 80))
        assertEquals(2, ThumbnailSampling.sample(161, 80, 80))
        assertEquals(2, ThumbnailSampling.sample(321, 80, 80))
        assertEquals(4, ThumbnailSampling.sample(322, 80, 80))
        assertEquals(64, ThumbnailSampling.sample(8192, 1, 80))
        assertEquals(128, ThumbnailSampling.sample(16384, 8192, 80))
        assertEquals(64, ThumbnailSampling.sample(1, 8192, 80))
        assertEquals(32, ThumbnailSampling.sample(8192, 8192, 160))
    }

    @Test
    fun largeTargetDoesNotOverflowIntoUnboundedSampling() {
        assertEquals(1, ThumbnailSampling.sample(8192, 8192, Int.MAX_VALUE))
    }

    @Test
    fun byteSourceBelongsToTheHostAndCannotBeClaimedAgainAfterDetachmentOrFailure() {
        val request = ThumbnailLoadOnce()
        assertTrue(request.claim())
        repeat(5) { assertFalse(request.claim()) }
        assertTrue(ThumbnailLoadOnce().claim())
    }
}
