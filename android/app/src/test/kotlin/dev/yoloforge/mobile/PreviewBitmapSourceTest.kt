package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test
import java.io.File

class PreviewBitmapSourceTest {
    @Test fun storedBlobDoesNotRequireOrDereferenceInlineBytes() {
        val file = File("archive-image.png")
        val source = PreviewBitmapSource.from(file, null)
        assertTrue(source is PreviewBitmapSource.Stored)
        assertSame(file, (source as PreviewBitmapSource.Stored).file)
    }

    @Test fun promptAndInlineArchiveImagesKeepTheExactBytes() {
        val bytes = byteArrayOf(1, 2, 3)
        val source = PreviewBitmapSource.from(null, bytes) as PreviewBitmapSource.Inline
        assertSame(bytes, source.bytes)
    }

    @Test fun absentOrAmbiguousSourcesAreRejectedBeforeDecoding() {
        assertThrows(IllegalArgumentException::class.java) { PreviewBitmapSource.from(null, null) }
        assertThrows(IllegalArgumentException::class.java) { PreviewBitmapSource.from(File("image"), byteArrayOf()) }
    }
}
