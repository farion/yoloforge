package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.widget.LinearLayout
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.util.concurrent.Callable
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ImageThumbnailComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun thumbnailFitsTheWholeBitmapAndOnlyTheNamedActionOpensThePreview() {
        val bitmap =
            Bitmap.createBitmap(100, 50, Bitmap.Config.ARGB_8888).apply {
                eraseColor(android.graphics.Color.RED)
            }
        var previews = 0
        compose.setContent {
            Box(Modifier.size(80.dp)) {
                YoloTheme { ImageThumbnailScreen("Original name", bitmap) { previews++ } }
            }
        }
        val image = compose.onNodeWithContentDescription("Bild vergrößern: Original name")
        image.assertIsDisplayed()
        val pixels = image.captureToImage().toPixelMap()
        assertEquals(Color.Red, pixels[pixels.width / 2, pixels.height / 2])
        assertEquals(Color(FactoryStyle.CELL), pixels[pixels.width / 2, pixels.height / 10])
        assertEquals(Color(FactoryStyle.CELL), pixels[pixels.width / 2, pixels.height * 9 / 10])
        compose.runOnIdle { assertEquals(0, previews) }
        image.performClick()
        compose.runOnIdle { assertEquals(1, previews) }
    }

    @Test
    fun aResultArrivingWhileDetachedSurvivesReattachmentWithoutAnotherByteRead() {
        val reads = AtomicInteger()
        val release = CountDownLatch(1)
        val bytes = png(100, 50)
        lateinit var parent: LinearLayout
        lateinit var image: ImageThumbnailView
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        parent = this
                        image =
                            ImageThumbnailView(
                                context,
                                "Archive",
                                Callable {
                                    reads.incrementAndGet()
                                    check(release.await(5, TimeUnit.SECONDS)) {
                                        "Test byte source was not released"
                                    }
                                    bytes
                                },
                                {},
                            )
                        addView(
                            image,
                            LinearLayout.LayoutParams(
                                FactoryStyle.dp(context, 80),
                                FactoryStyle.dp(context, 80),
                            ),
                        )
                    }
                }
            )
        }
        try {
            compose.waitUntil(5_000) { reads.get() == 1 }
            compose.runOnIdle { parent.removeView(image) }
            release.countDown()
            compose.waitUntil(5_000) { image.bitmap != null }
            compose.runOnIdle {
                assertNull(image.parent)
                parent.addView(image)
            }
            val node = compose.onNodeWithContentDescription("Bild vergrößern: Archive")
            node.assertIsDisplayed()
            compose.waitUntil(5_000) {
                val pixels = node.captureToImage().toPixelMap()
                pixels[pixels.width / 2, pixels.height / 2] == Color.Red
            }
            compose.runOnIdle {
                image.disposeComposition()
                image.createComposition()
                assertEquals(1, reads.get())
            }
            node.assertIsDisplayed()
            compose.runOnIdle { assertEquals(1, reads.get()) }
        } finally {
            release.countDown()
        }
    }

    @Test
    fun failedReadKeepsTheNamedPlaceholderClickableAndDoesNotRetryOnReattachment() {
        val reads = AtomicInteger()
        val previews = AtomicInteger()
        lateinit var parent: LinearLayout
        lateinit var image: ImageThumbnailView
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        parent = this
                        image =
                            ImageThumbnailView(
                                context,
                                "Unavailable archive",
                                Callable {
                                    reads.incrementAndGet()
                                    throw IOException("Original thumbnail failure")
                                },
                                { previews.incrementAndGet() },
                            )
                        addView(
                            image,
                            LinearLayout.LayoutParams(
                                FactoryStyle.dp(context, 80),
                                FactoryStyle.dp(context, 80),
                            ),
                        )
                    }
                }
            )
        }
        compose.waitUntil(5_000) { reads.get() == 1 }
        compose.onNodeWithContentDescription("Bild vergrößern: Unavailable archive").performClick()
        compose.runOnIdle {
            parent.removeView(image)
            parent.addView(image)
        }
        compose
            .onNodeWithContentDescription("Bild vergrößern: Unavailable archive")
            .assertIsDisplayed()
        compose.runOnIdle {
            assertEquals(1, reads.get())
            assertEquals(1, previews.get())
        }
    }

    @Test
    fun decoderRejectsMalformedDataButSamplesLargeBoundsAndKeepsTheAspectRatio() {
        assertNull(ThumbnailDecoder.decode(byteArrayOf(1, 2, 3), 80))
        val large = requireNotNull(ThumbnailDecoder.decode(png(16384, 1), 80))
        try {
            assertTrue(large.width <= 160)
        } finally {
            large.recycle()
        }
        val decoded = requireNotNull(ThumbnailDecoder.decode(png(640, 320), 80))
        try {
            assertEquals(160, decoded.width)
            assertEquals(80, decoded.height)
        } finally {
            decoded.recycle()
        }
    }

    private fun png(width: Int, height: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        return try {
            bitmap.eraseColor(android.graphics.Color.RED)
            ByteArrayOutputStream().use { output ->
                assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, output))
                output.toByteArray()
            }
        } finally {
            bitmap.recycle()
        }
    }
}
