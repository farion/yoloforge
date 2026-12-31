package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.os.Looper
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class ImagePreviewRepositoryTest {
    private fun image(): File {
        val file =
            File.createTempFile(
                "preview-test-",
                ".png",
                InstrumentationRegistry.getInstrumentation().targetContext.cacheDir,
            )
        val bitmap = Bitmap.createBitmap(20, 10, Bitmap.Config.ARGB_8888)
        try {
            file.outputStream().use {
                assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it))
            }
        } finally {
            bitmap.recycle()
        }
        return file
    }

    @Test
    fun rejectedLateDeliveryDeletesTheStoredBlob() = runBlocking {
        val file = image()
        var delivered: PreviewImage? = null
        try {
            ImagePreviewRepository(file.parentFile!!) {
                    assertNotSame(Looper.getMainLooper(), Looper.myLooper())
                    PreviewBitmapSource.Stored(file)
                }
                .load {
                    assertSame(Looper.getMainLooper(), Looper.myLooper())
                    delivered = it
                    false
                }
            assertEquals(20, requireNotNull(delivered).width)
            assertFalse(file.exists())
        } finally {
            file.delete()
        }
    }

    @Test
    fun acceptedWindowRetainsOriginalUntilItsDecoderCloses() = runBlocking {
        val file = image()
        var delivered: PreviewImage? = null
        try {
            ImagePreviewRepository(file.parentFile!!) { PreviewBitmapSource.Stored(file) }
                .load {
                    delivered = it
                    true
                }
            assertTrue(file.exists())
            assertEquals(20, requireNotNull(delivered).width)
            val decoder = requireNotNull(delivered).retain()
            requireNotNull(delivered).close()
            assertTrue(file.exists())
            decoder.close()
            assertFalse(file.exists())
        } finally {
            delivered?.close()
            file.delete()
        }
    }

    @Test
    fun decodeFailureDeletesTheTemporaryFileAndNeverCallsTheWindow() = runBlocking {
        val file =
            File.createTempFile(
                "invalid-preview-",
                ".png",
                InstrumentationRegistry.getInstrumentation().targetContext.cacheDir,
            )
        file.writeText("not an image")
        try {
            try {
                ImagePreviewRepository(file.parentFile!!) { PreviewBitmapSource.Stored(file) }
                    .load {
                        fail("Invalid image delivered")
                        true
                    }
                fail("Invalid image accepted")
            } catch (_: java.io.IOException) {}
            assertFalse(file.exists())
        } finally {
            file.delete()
        }
    }
}
