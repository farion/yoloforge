package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.BitmapRegionDecoder
import android.graphics.Rect
import android.os.Looper
import java.io.File
import java.util.concurrent.Executors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ImageOriginalRepositoryTest {
    @Test
    fun gifFirstFrameKeepsOriginalDetailsAndRejectedInlineDeliveryCleansTheFile() {
        val main = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        Dispatchers.setMain(main)
        val input =
            java.awt.image.BufferedImage(10001, 7, java.awt.image.BufferedImage.TYPE_INT_RGB)
        input.setRGB(9999, 3, java.awt.Color.RED.rgb)
        val bytes = java.io.ByteArrayOutputStream()
        assertTrue(javax.imageio.ImageIO.write(input, "gif", bytes))
        var delivered: PreviewImage? = null
        try {
            runBlocking {
                ImagePreviewRepository(File(requireNotNull(System.getProperty("java.io.tmpdir")))) {
                        PreviewBitmapSource.Inline(bytes.toByteArray())
                    }
                    .load {
                        delivered = it
                        assertEquals(10001, it.width)
                        assertArrayEquals(
                            byteArrayOf(0x89.toByte(), 0x50, 0x4e, 0x47),
                            it.file.readBytes().copyOf(4),
                        )
                        val decoder =
                            it.file.inputStream().use { stream ->
                                BitmapRegionDecoder.newInstance(stream)
                            }
                        val region =
                            requireNotNull(decoder).decodeRegion(Rect(9998, 2, 10001, 5), null)
                        assertEquals(
                            android.graphics.Color.RED,
                            requireNotNull(region).getPixel(1, 1),
                        )
                        region.recycle()
                        decoder.recycle()
                        false
                    }
            }
            assertFalse(requireNotNull(delivered).file.exists())
        } finally {
            delivered?.close()
            Dispatchers.resetMain()
            main.close()
        }
    }

    @Test
    fun originalBeyondBothOldLimitsKeepsItsFarPixelsAndFileUntilDecoderRelease() {
        val main = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        Dispatchers.setMain(main)
        val file = File.createTempFile("original-pixels-", ".png")
        val original = Bitmap.createBitmap(10001, 7, Bitmap.Config.ARGB_8888)
        original.eraseColor(android.graphics.Color.BLUE)
        original.setPixel(9999, 3, android.graphics.Color.RED)
        try {
            val encoded = java.io.ByteArrayOutputStream()
            assertTrue(original.compress(Bitmap.CompressFormat.PNG, 100, encoded))
            file.writeBytes(encoded.toByteArray())
            original.recycle()
            runBlocking {
                var delivered: PreviewImage? = null
                ImagePreviewRepository(file.parentFile!!) {
                        assertNotSame(Looper.getMainLooper(), Looper.myLooper())
                        PreviewBitmapSource.Stored(file)
                    }
                    .load {
                        delivered = it
                        true
                    }
                val image = requireNotNull(delivered)
                assertEquals(10001, image.width)
                assertTrue(file.exists())
                val lease = image.retain()
                image.close()
                assertTrue(file.exists())
                // Use the same Android region-decoder API as Telephoto, without a full-image
                // bitmap.
                val decoder = file.inputStream().use { BitmapRegionDecoder.newInstance(it) }
                val region = requireNotNull(decoder).decodeRegion(Rect(9998, 2, 10001, 5), null)
                assertEquals(android.graphics.Color.RED, requireNotNull(region).getPixel(1, 1))
                region.recycle()
                decoder.recycle()
                lease.close()
                assertFalse(file.exists())
            }
        } finally {
            file.delete()
            Dispatchers.resetMain()
            main.close()
        }
    }

    @Test
    fun rejectedDeliveryDeletesOriginalAndInvalidHeadersAreNotDelivered() {
        val main = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        Dispatchers.setMain(main)
        val file = File.createTempFile("invalid-original-", ".png")
        file.writeText("not an image")
        try {
            runBlocking {
                try {
                    ImagePreviewRepository(file.parentFile!!) { PreviewBitmapSource.Stored(file) }
                        .load {
                            fail("Invalid image delivered")
                            true
                        }
                    fail("Invalid header accepted")
                } catch (_: java.io.IOException) {}
            }
            assertFalse(file.exists())
        } finally {
            file.delete()
            Dispatchers.resetMain()
            main.close()
        }
    }
}
