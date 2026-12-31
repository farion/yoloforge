package dev.yoloforge.mobile

import kotlin.test.*

class ComposerAttachmentsTest {
    @Test
    fun wrappedAndUnpaddedImageDataReachTheNativeDecoderAsBytes() {
        val signature = byteArrayOf(-119, 80, 78, 71)
        assertContentEquals(signature, composerThumbnailBytes("iVBO\r\nRw=="))
        assertContentEquals(signature, composerThumbnailBytes("iVBORw"))
        assertNull(composerThumbnailBytes("A"))
    }

    @Test
    fun thumbnailLimitAppliesToDecodedBytesEvenAtIdenticalEncodedLength() {
        val prefix = "AAAA".repeat(1_398_101)
        assertEquals(4_194_304, composerThumbnailBytes(prefix + "AA==")?.size)
        assertNull(composerThumbnailBytes(prefix + "AAA="))
        assertNull(composerThumbnailBytes(prefix + "AAAAAAAA"))
    }
}
