package dev.yoloforge.mobile

import android.graphics.Bitmap
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalContext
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
