package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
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
import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class ImagePreviewComposeTest {
    @get:Rule val compose = createComposeRule()
    private val originals = mutableListOf<PreviewImage>()

    @After
    fun releaseOriginals() {
        originals.forEach { it.close() }
    }

    private fun original(width: Int = 32, height: Int = 32): PreviewImage {
        val file =
            File.createTempFile(
                "viewer-test-",
                ".png",
                androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
                    .targetContext
                    .cacheDir,
            )
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        try {
            file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
        } finally {
            bitmap.recycle()
        }
        return PreviewImage(file, width, height).also { originals.add(it) }
    }

    @Test
    fun realDialogProvidesCompositionOwnersAndDismissesBeforeDeletingTheAttachment() {
        lateinit var context: Context
        lateinit var dialog: ImagePreviewDialog
        val events = mutableListOf<String>()
        compose.setContent {
            context = LocalContext.current
            Text("Underlying conversation")
        }
        compose.runOnIdle {
            dialog =
                ImagePreviewDialog(
                    context,
                    "Attachment",
                    {
                        org.junit.Assert.assertFalse(dialog.isShowing)
                        events.add("delete")
                    },
                )
            dialog.setOnDismissListener { events.add("dismiss") }
            dialog.show()
            dialog.showImage(original(4, 4))
            assertEquals(-1, dialog.window!!.attributes.width)
            assertEquals(-1, dialog.window!!.attributes.height)
        }
        try {
            compose.onNodeWithContentDescription("Bildvorschau: Attachment").assertIsDisplayed()
            compose.onNodeWithContentDescription("Bild entfernen: Attachment").performClick()
            compose.onNodeWithText("Underlying conversation").assertIsDisplayed()
            compose.runOnIdle { assertEquals(listOf("delete", "dismiss"), events.sorted()) }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun originalActionsRemainAvailableAndPinchingZoomsTheImage() {
        lateinit var context: Context
        var saved = 0
        var shared = 0
        var closed = 0
        val bitmap = original()
        compose.setContent {
            context = LocalContext.current
            YoloTheme {
                ImagePreviewScreen(
                    "Original",
                    bitmap,
                    { closed++ },
                    null,
                    { saved++ },
                    { shared++ },
                )
            }
        }
        compose.onNodeWithText(context.getString(R.string.preview_save)).performClick()
        compose.onNodeWithText(context.getString(R.string.preview_share)).performClick()
        val image = compose.onNodeWithContentDescription("Bildvorschau: Original")
        image.performTouchInput {
            pinch(
                center - Offset(20f, 0f),
                center + Offset(20f, 0f),
                center - Offset(80f, 0f),
                center + Offset(80f, 0f),
            )
        }
        image.assert(
            SemanticsMatcher("Image is zoomed") {
                it.config[SemanticsProperties.StateDescription] != "Zoom 100%"
            }
        )
        compose.runOnIdle {
            assertEquals(1, saved)
            assertEquals(1, shared)
            assertEquals(0, closed)
        }
    }

    @Test
    fun archivePreviewLoadsWithoutCreatingADeleteActionOrInvokingClose() {
        val bitmap = mutableStateOf<PreviewImage?>(null)
        var closed = 0
        compose.setContent {
            YoloTheme { ImagePreviewScreen("Archive", bitmap.value, { closed++ }, null) }
        }
        compose.onNodeWithContentDescription("Bildvorschau schließen").assertIsDisplayed()
        compose.onNodeWithContentDescription("Bildvorschau: Archive").assertDoesNotExist()
        compose.onNodeWithContentDescription("Bild entfernen: Archive").assertDoesNotExist()
        compose.runOnIdle { bitmap.value = original(4, 4) }
        compose.onNodeWithContentDescription("Bildvorschau: Archive").assertIsDisplayed()
        compose.runOnIdle { assertEquals(0, closed) }
        compose.onNodeWithContentDescription("Bildvorschau schließen").performClick()
        compose.runOnIdle { assertEquals(1, closed) }
    }

    @Test
    fun attachmentDeletionRemainsExplicitDuringLoadingAndAfterRecomposition() {
        val bitmap = mutableStateOf<PreviewImage?>(null)
        var removed = 0
        var closed = 0
        compose.setContent {
            YoloTheme { ImagePreviewScreen("Draft", bitmap.value, { closed++ }, { removed++ }) }
        }
        compose.onNodeWithContentDescription("Bild entfernen: Draft").assertIsDisplayed()
        compose.runOnIdle { bitmap.value = original(4, 4) }
        compose.onNodeWithContentDescription("Bildvorschau: Draft").assertIsDisplayed()
        compose.runOnIdle {
            assertEquals(0, removed)
            assertEquals(0, closed)
        }
        compose.onNodeWithContentDescription("Bild entfernen: Draft").performClick()
        compose.runOnIdle {
            assertEquals(1, removed)
            assertEquals(0, closed)
        }
    }
}
