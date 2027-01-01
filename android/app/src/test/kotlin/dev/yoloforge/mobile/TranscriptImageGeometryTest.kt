package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.view.View
import android.widget.LinearLayout
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasProgressBarRangeInfo
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TranscriptImageGeometryTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun loadingBarIsInsideTheImageAndDisappearsWhenLoadingFinishes() {
        val loading = mutableStateOf(true)
        compose.setContent {
            YoloTheme { ImageThumbnailScreen("Screenshot", null, loading = loading.value) {} }
        }
        compose
            .onAllNodes(
                hasProgressBarRangeInfo(ProgressBarRangeInfo.Indeterminate),
                useUnmergedTree = true,
            )
            .assertCountEquals(1)
        compose.runOnIdle { loading.value = false }
        compose
            .onAllNodes(
                hasProgressBarRangeInfo(ProgressBarRangeInfo.Indeterminate),
                useUnmergedTree = true,
            )
            .assertCountEquals(0)
    }

    @Test
    fun transcriptBoundsStayFixedFromPlaceholderThroughWideTallAndSquareImages() {
        val bitmap = mutableStateOf<Bitmap?>(null)
        var previews = 0
        compose.setContent {
            Box(Modifier.size(80.dp)) {
                YoloTheme { ImageThumbnailScreen("Screenshot", bitmap.value) { previews++ } }
            }
        }
        val image = compose.onNodeWithContentDescription("Bild vergrößern: Screenshot")
        val placeholderBounds = image.getUnclippedBoundsInRoot()
        for ((width, height) in listOf(2000 to 150, 150 to 2000, 80 to 80)) {
            compose.runOnIdle {
                bitmap.value = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            }
            assertEquals(placeholderBounds, image.getUnclippedBoundsInRoot())
            image.performClick()
        }
        compose.runOnIdle { assertEquals(3, previews) }
    }

    @Test
    @Config(qualifiers = "w400dp-h1100dp")
    fun archivedAndSubmittedImagesFitTheAvailableWidthAndSubmittedImagesStack() {
        val width = mutableStateOf(320.dp)
        val previews = mutableListOf<Int>()
        compose.setContent {
            Box(Modifier.width(width.value)) {
                YoloTheme {
                    Column {
                        AndroidView(
                            factory = {
                                ImageThumbnailView(
                                    it,
                                    "Archive",
                                    bytes = { ByteArray(0) },
                                    open = {},
                                )
                            },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        SubmittedPromptScreen(
                            SubmittedPromptContent(
                                listOf(
                                    ComposerAttachment(0, "First", ""),
                                    ComposerAttachment(1, "Second", ""),
                                ),
                                emptyList(),
                                null,
                            ),
                            { previews.add(it) },
                            {},
                        )
                    }
                }
            }
        }
        val archive = compose.onNodeWithContentDescription("Bild vergrößern: Archive")
        val first = compose.onNodeWithContentDescription("Bild vergrößern: First")
        val second = compose.onNodeWithContentDescription("Bild vergrößern: Second")
        for (available in listOf(320.dp, 180.dp)) {
            compose.runOnIdle { width.value = available }
            val archiveBounds = archive.getUnclippedBoundsInRoot()
            val firstBounds = first.getUnclippedBoundsInRoot()
            val secondBounds = second.getUnclippedBoundsInRoot()
            assertEquals(available, archiveBounds.right - archiveBounds.left)
            assertEquals(available, firstBounds.right - firstBounds.left)
            assertEquals(available, secondBounds.right - secondBounds.left)
            assertEquals(firstBounds.left, secondBounds.left)
            assertTrue(firstBounds.bottom < secondBounds.top)
        }
        first.performClick()
        compose.runOnIdle { assertEquals(listOf(0), previews) }
    }

    @Test
    fun aRebuiltRowCanUseTheDecodedAttachmentBeforeItsFirstLayout() {
        val cache = TranscriptThumbnailCache()
        val first = cache.request("attachment", 80)
        val decoded = Bitmap.createBitmap(100, 50, Bitmap.Config.ARGB_8888)
        first.bitmap = decoded
        val rebuilt = cache.request("attachment", 80)
        assertSame(decoded, rebuilt.bitmap)
        assertNotSame(first, cache.request("changed attachment", 80))
        assertNotSame(first, cache.request("attachment", 160))
    }

    @Test
    fun temporaryLayoutClampingDoesNotMakeTheReaderFollowNewMessages() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val viewport = ConversationViewport(context)
        val scroll = viewport.scroll
        val transcript = LinearLayout(context)
        val row = View(context)
        scroll.addView(transcript)
        transcript.addView(row, LinearLayout.LayoutParams(200, 600))
        fun layout() {
            val bounds = View.MeasureSpec.makeMeasureSpec(200, View.MeasureSpec.EXACTLY)
            scroll.measure(bounds, bounds)
            scroll.layout(0, 0, 200, 200)
        }
        layout()
        scroll.restoreReadingPosition(-100)
        assertEquals(300, scroll.scrollY)
        row.layoutParams = LinearLayout.LayoutParams(200, 200)
        layout()
        assertEquals(0, scroll.scrollY)
        assertFalse(scroll.following)
        row.layoutParams = LinearLayout.LayoutParams(200, 800)
        layout()
        assertEquals(0, scroll.scrollY)
        assertFalse(scroll.following)
    }
}
