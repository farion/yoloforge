package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.util.Base64
import java.io.ByteArrayOutputStream
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ClipboardImagesTest {
    private fun original(): JSONObject {
        val bitmap = Bitmap.createBitmap(64, 32, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.TRANSPARENT)
        for (x in 32 until 64) for (y in 0 until 32) bitmap.setPixel(x, y, Color.argb(128, 0, 0, 0))
        val output = ByteArrayOutputStream()
        assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, output))
        bitmap.recycle()
        return JSONObject()
            .put("name", "source.png")
            .put("mime", "image/png")
            .put("data", Base64.encodeToString(output.toByteArray(), Base64.NO_WRAP))
    }

    @Test
    fun jpegIsDefaultAndOriginalSurvivesPersistenceAndRepeatedSwitching() {
        val source = original()
        val sourceBytes = source.getString("data")
        var image = ClipboardImages.prepare(source)
        val jpeg = ClipboardImages.wire(image).toString()
        assertEquals("clipboard.jpg", image.getString("name"))
        assertEquals("image/jpeg", image.getString("mime"))
        assertEquals(false, ClipboardImages.originalSelected(image))
        val savedDraft =
            JSONObject().put("prompt", "Image").put("images", org.json.JSONArray(listOf(image)))
        val sent =
            JSONObject().put("prompt", "Image").put("images", ClipboardImages.wire(listOf(image)))
        assertTrue(SentDraft.matches(savedDraft, sent, sent, "prompt"))
        val retained =
            requireNotNull(
                ClipboardImages.retainedDraft(savedDraft, JSONObject().put("id", "ticket"))
            )
        val retainedImage = retained.getJSONArray("images").getJSONObject(0)
        ClipboardImages.select(retainedImage, true)
        assertEquals(sourceBytes, retainedImage.getString("data"))
        ClipboardImages.select(image, true)
        assertFalse(SentDraft.matches(savedDraft, sent, sent, "prompt"))
        ClipboardImages.select(image, false)
        repeat(10) {
            ClipboardImages.select(image, true)
            assertEquals(sourceBytes, image.getString("data"))
            assertEquals("image/png", image.getString("mime"))
            assertEquals("clipboard.png", image.getString("name"))
            assertEquals(3, ClipboardImages.wire(listOf(image)).getJSONObject(0).length())
            image = JSONObject(image.toString())
            ClipboardImages.select(image, false)
            assertEquals(jpeg, ClipboardImages.wire(image).toString())
            ClipboardImages.select(image, false)
            assertEquals(jpeg, ClipboardImages.wire(image).toString())
        }
        val legacy = JSONObject("""{"name":"old.png","mime":"image/png","data":"AAAA"}""")
        assertNull(ClipboardImages.originalSelected(legacy))
        ClipboardImages.select(legacy, true)
        assertEquals("AAAA", legacy.getString("data"))
    }

    @Test
    fun transparencyIsWhiteInJpegAndAlphaIsRetainedInOriginal() {
        val image = ClipboardImages.prepare(original())
        fun decode(): Bitmap {
            val bytes = Base64.decode(image.getString("data"), Base64.NO_WRAP)
            return requireNotNull(BitmapFactory.decodeByteArray(bytes, 0, bytes.size))
        }
        val jpeg = decode()
        assertEquals(64, jpeg.width)
        assertEquals(32, jpeg.height)
        val white = jpeg.getPixel(8, 8)
        assertTrue(Color.red(white) >= 250 && Color.green(white) >= 250 && Color.blue(white) >= 250)
        val gray = jpeg.getPixel(48, 8)
        assertTrue(Color.red(gray) in 124..131)
        jpeg.recycle()
        ClipboardImages.select(image, true)
        val png = decode()
        assertEquals(0, Color.alpha(png.getPixel(8, 8)))
        assertEquals(128, Color.alpha(png.getPixel(48, 8)))
        png.recycle()
    }

    @Test
    fun malformedClipboardImageIsRejected() {
        val bad = original().put("data", Base64.encodeToString(byteArrayOf(1, 2, 3), 0))
        assertThrows(ClipboardImageFailure::class.java) { ClipboardImages.prepare(bad) }
    }
}
