package dev.yoloforge.mobile

import android.graphics.Bitmap
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

// Telephoto passes a real Android file descriptor to BitmapRegionDecoder.
// Windows host JVM descriptors cannot be passed to Robolectric's native CRT decoder.
class ImageViewerPixelsTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun actualPixelsMatchOriginalAcrossTheCenterAfterFit() {
        val cache = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir
        val file = File.createTempFile("fine-detail-", ".png", cache)
        val pixels = Bitmap.createBitmap(9217, 1025, Bitmap.Config.ARGB_8888)
        val row = IntArray(pixels.width)
        for (y in 0 until pixels.height) {
            for (x in row.indices) row[x] =
                android.graphics.Color.rgb(
                    (x and 1) * 255,
                    (y and 1) * 255,
                    (x * 37 + y * 11) and 255,
                )
            pixels.setPixels(row, 0, row.size, 0, y, row.size, 1)
        }
        file.outputStream().use { assertTrue(pixels.compress(Bitmap.CompressFormat.PNG, 100, it)) }
        val original = PreviewImage(file, pixels.width, pixels.height)
        lateinit var context: android.content.Context
        lateinit var view: android.view.View
        compose.setContent {
            context = LocalContext.current
            view = LocalView.current
            YoloTheme { ImagePreviewScreen("Detail", original, {}, null) }
        }
        try {
            val surface =
                compose.onNodeWithContentDescription(
                    context.getString(R.string.preview_image, "Detail")
                )
            val spinner =
                compose.onAllNodes(
                    SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo)
                )
            compose.waitUntil(15_000) { spinner.fetchSemanticsNodes().isEmpty() }
            compose.onNodeWithText(context.getString(R.string.preview_actual)).performClick()
            val bounds = surface.fetchSemanticsNode().boundsInRoot
            val rendered =
                Bitmap.createBitmap(
                    bounds.width.toInt(),
                    bounds.height.toInt(),
                    Bitmap.Config.ARGB_8888,
                )
            fun render() {
                compose.waitUntil(15_000) { spinner.fetchSemanticsNodes().isEmpty() }
                compose.runOnIdle {
                    view.draw(
                        android.graphics.Canvas(rendered).apply {
                            translate(-bounds.left, -bounds.top)
                        }
                    )
                }
            }
            render()
            val left = (rendered.width - pixels.width) / 2
            val top = (rendered.height - pixels.height) / 2
            for (y in rendered.height / 2 - 32 until rendered.height / 2 + 32) {
                for (x in rendered.width / 2 - 64 until rendered.width / 2 + 64) {
                    assertEquals(
                        "$x,$y",
                        pixels.getPixel(x - left, y - top),
                        rendered.getPixel(x, y),
                    )
                }
            }
            val centered = surface.fetchSemanticsNode().config[SemanticsProperties.StateDescription]
            surface.performTouchInput {
                swipe(center, center + Offset(50.5f, 20.25f), durationMillis = 1000)
            }
            render()
            assertNotEquals(
                centered,
                surface.fetchSemanticsNode().config[SemanticsProperties.StateDescription],
            )
            // Alternating one-pixel lines must stay discrete even after a fractional drag.
            for (x in 0 until rendered.width - 1) {
                val a = rendered.getPixel(x, rendered.height / 2)
                val b = rendered.getPixel(x + 1, rendered.height / 2)
                assertEquals(
                    255,
                    kotlin.math.abs(android.graphics.Color.red(a) - android.graphics.Color.red(b)),
                )
            }
            surface.performTouchInput {
                advanceEventTime(500)
                down(0, center - Offset(20f, 0f))
                down(1, center + Offset(20f, 0f))
                for (distance in 25..120 step 5) {
                    updatePointerTo(0, center - Offset(distance.toFloat(), 0f))
                    updatePointerTo(1, center + Offset(distance.toFloat(), 0f))
                    move()
                }
                up(1)
                up(0)
            }
            render()
            // A magnified fit bitmap has no red/black line pairs left.
            val line =
                (0 until rendered.width).map {
                    android.graphics.Color.red(rendered.getPixel(it, rendered.height / 2))
                }
            assertTrue(line.max() - line.min() > 200)
            val transitions = line.zipWithNext().count { (a, b) -> (a > 127) != (b > 127) }
            assertTrue(
                "$transitions lines, ${surface.fetchSemanticsNode().config[SemanticsProperties.StateDescription]}",
                transitions in 2..rendered.width / 2,
            )
        } finally {
            original.close()
            pixels.recycle()
        }
    }
}
