package dev.yoloforge.mobile

import android.content.res.AssetManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.Drawable
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.util.HashSet
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith


@RunWith(AndroidJUnit4::class)
class SectionBackgroundTest {
    @Test
    fun menuArtworkIsPackagedAndCoversOnlyTheViewport() {
        val assets = InstrumentationRegistry.getInstrumentation().getTargetContext().getAssets()
        val background = SectionBackground()
        val artwork = HashSet<String>()
        for (section in Section.values()) {
            val drawable = requireNotNull(background.drawable(assets, section.artwork))
            if (section == Section.LOG) {
                assertNull(drawable)
                continue
            }
            assertNotNull(section.name, drawable)
            artwork.add(requireNotNull(section.artwork))
            val bitmap = Bitmap.createBitmap(34, 66, Bitmap.Config.ARGB_8888)
            drawable.setBounds(1, 1, 33, 65)
            drawable.draw(Canvas(bitmap))
            assertEquals(255, Color.alpha(bitmap.getPixel(1, 1)).toLong())
            assertEquals(255, Color.alpha(bitmap.getPixel(32, 64)).toLong())
            assertEquals(Color.TRANSPARENT.toLong(), bitmap.getPixel(0, 32).toLong())
            assertEquals(Color.TRANSPARENT.toLong(), bitmap.getPixel(17, 0).toLong())
        }
        assertEquals(7, artwork.size.toLong())
    }
}

