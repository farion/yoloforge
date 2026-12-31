package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.net.Uri
import android.util.Base64
import androidx.core.graphics.createBitmap
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.IOException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ProjectLogoRepositoryTest {
    @Test
    fun normalizationKeepsCenterCropDimensionsPixelsAndClosesItsStreamOffTheCallingThread() =
        runBlocking {
            val source = createBitmap(256, 128, Bitmap.Config.ARGB_8888)
            val bytes =
                try {
                    source.eraseColor(Color.RED)
                    Canvas(source)
                        .drawRect(64f, 0f, 192f, 128f, Paint().apply { color = Color.GREEN })
                    ByteArrayOutputStream()
                        .also { source.compress(Bitmap.CompressFormat.PNG, 100, it) }
                        .toByteArray()
                } finally {
                    source.recycle()
                }
            val caller = Thread.currentThread()
            var closed = false
            val repository = ProjectLogoRepository {
                assertNotSame(caller, Thread.currentThread())
                object : ByteArrayInputStream(bytes) {
                    override fun close() {
                        closed = true
                        super.close()
                    }
                }
            }
            val result = repository.read(Uri.parse("content://fixture/logo"))
            assertTrue(closed)
            val png = Base64.decode(result.getString("png_base64"), Base64.NO_WRAP)
            val image = requireNotNull(BitmapFactory.decodeByteArray(png, 0, png.size))
            try {
                assertEquals(128, image.width)
                assertEquals(128, image.height)
                assertEquals(Color.GREEN, image.getPixel(64, 64))
            } finally {
                image.recycle()
            }
        }

    @Test
    fun unsupportedImageFailsWithoutLeakingTheSourceStream() = runBlocking {
        var closed = false
        val repository = ProjectLogoRepository {
            object : ByteArrayInputStream(byteArrayOf(1, 2, 3)) {
                override fun close() {
                    closed = true
                    super.close()
                }
            }
        }
        try {
            repository.read(Uri.parse("content://fixture/invalid"))
            fail("Unsupported image accepted")
        } catch (_: IOException) {
            assertTrue(closed)
        }
    }
}
