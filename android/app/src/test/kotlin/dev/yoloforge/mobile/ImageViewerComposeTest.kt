package dev.yoloforge.mobile

import android.graphics.Bitmap
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pinch
import androidx.compose.ui.test.swipe
import java.io.File
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.LEGACY)
class ImageViewerComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun actualPixelsMatchOriginalAcrossTheCenterAfterFit() {
        val file = File.createTempFile("fine-detail-", ".png")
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

    @Test
    fun failedOriginalDownloadLeavesExportAndCloseAvailable() {
        var saved = 0
        var shared = 0
        var closed = 0
        lateinit var context: android.content.Context
        compose.setContent {
            context = LocalContext.current
            YoloTheme {
                ImagePreviewScreen(
                    "Failed",
                    null,
                    { closed++ },
                    null,
                    { saved++ },
                    { shared++ },
                    true,
                )
            }
        }
        compose.onNodeWithText(context.getString(R.string.preview_failed)).assertIsDisplayed()
        compose
            .onNodeWithText(context.getString(R.string.preview_save))
            .assertIsDisplayed()
            .performClick()
        compose
            .onNodeWithText(context.getString(R.string.preview_share))
            .assertIsDisplayed()
            .performClick()
        compose
            .onNodeWithContentDescription(context.getString(R.string.preview_close))
            .assertIsDisplayed()
            .performClick()
        compose.runOnIdle {
            assertEquals(1, saved)
            assertEquals(1, shared)
            assertEquals(1, closed)
        }
    }

    @Test
    fun fitActualZoomAndPanKeepOriginalActionsReachable() {
        val file = File.createTempFile("viewer-compose-", ".png")
        val bitmap = Bitmap.createBitmap(10001, 100, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(android.graphics.Color.BLUE)
        val encoded = java.io.ByteArrayOutputStream()
        assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, encoded))
        file.writeBytes(encoded.toByteArray())
        bitmap.recycle()
        val original = PreviewImage(file, 10001, 100)
        var saved = 0
        var shared = 0
        var closed = 0
        lateinit var context: android.content.Context
        compose.setContent {
            context = LocalContext.current
            YoloTheme {
                ImagePreviewScreen(
                    "Original",
                    original,
                    { closed++ },
                    null,
                    { saved++ },
                    { shared++ },
                )
            }
        }
        try {
            val actual = compose.onNodeWithText(context.getString(R.string.preview_actual))
            compose.waitUntil(10_000) {
                !actual.fetchSemanticsNode().config.contains(SemanticsProperties.Disabled)
            }
            val image =
                compose.onNodeWithContentDescription(
                    context.getString(R.string.preview_image, "Original")
                )
            val fit = image.fetchSemanticsNode().config[SemanticsProperties.StateDescription]
            assertFalse(fit.startsWith(context.getString(R.string.preview_zoom, 100)))
            actual.performClick()
            val centeredActual =
                image.fetchSemanticsNode().config[SemanticsProperties.StateDescription]
            assertTrue(centeredActual.startsWith(context.getString(R.string.preview_zoom, 100)))
            image.performTouchInput { swipe(center, center + Offset(100f, 0f)) }
            val panned = image.fetchSemanticsNode().config[SemanticsProperties.StateDescription]
            assertNotEquals(centeredActual, panned)
            assertTrue(panned.startsWith(context.getString(R.string.preview_zoom, 100)))
            image.performTouchInput {
                pinch(
                    center - Offset(20f, 0f),
                    center + Offset(20f, 0f),
                    center - Offset(60f, 0f),
                    center + Offset(60f, 0f),
                )
            }
            image.assert(
                SemanticsMatcher("Zoom increased from original pixels") {
                    !it.config[SemanticsProperties.StateDescription].startsWith(
                        context.getString(R.string.preview_zoom, 100)
                    )
                }
            )
            actual.performClick()
            image.assert(
                SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, centeredActual)
            )
            compose.onNodeWithText(context.getString(R.string.preview_fit)).performClick()
            image.assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, fit))
            compose
                .onNodeWithText(context.getString(R.string.preview_save))
                .assertIsDisplayed()
                .performClick()
            compose
                .onNodeWithText(context.getString(R.string.preview_share))
                .assertIsDisplayed()
                .performClick()
            compose.runOnIdle {
                assertEquals(1, saved)
                assertEquals(1, shared)
                assertEquals(0, closed)
            }
            compose
                .onNodeWithContentDescription(context.getString(R.string.preview_close))
                .assertIsDisplayed()
                .performClick()
            compose.runOnIdle { assertEquals(1, closed) }
        } finally {
            compose.runOnIdle { original.close() }
            file.delete()
        }
    }
}
