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
        val prefix = "AAAA".repeat(11_184_810)
        assertEquals(33_554_432, composerThumbnailBytes(prefix + "AAA=")?.size)
        assertNull(composerThumbnailBytes(prefix + "AAAA"))
        assertNull(composerThumbnailBytes(prefix + "AAAAAAAA"))
    }
}
