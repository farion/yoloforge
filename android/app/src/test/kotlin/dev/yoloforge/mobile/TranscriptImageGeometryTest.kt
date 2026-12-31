package dev.yoloforge.mobile

import android.graphics.Bitmap
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasProgressBarRangeInfo
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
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
    fun transcriptBoundsFitWideTallAndSquareImagesAndRemainClickable() {
        val bitmap = mutableStateOf<Bitmap?>(null)
        var previews = 0
        compose.setContent {
            YoloTheme {
                ImageThumbnailScreen("Screenshot", bitmap.value, fitContent = true) { previews++ }
            }
        }
        val image = compose.onNodeWithContentDescription("Bild vergrößern: Screenshot")
        for ((width, height) in listOf(2000 to 150, 150 to 2000, 80 to 80)) {
            compose.runOnIdle {
                bitmap.value = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            }
            val bounds = image.getUnclippedBoundsInRoot()
            val scale = 80f / maxOf(width, height)
            assertEquals(width * scale, (bounds.right - bounds.left).value, 1f)
            assertEquals(height * scale, (bounds.bottom - bounds.top).value, 1f)
            image.performClick()
        }
        compose.runOnIdle { assertEquals(3, previews) }
    }
}
