package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.content.Context
import androidx.compose.runtime.mutableStateOf
import androidx.compose.material3.Text
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class ImagePreviewComposeTest {
    @get:Rule val compose = createComposeRule()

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
            dialog = ImagePreviewDialog(context, "Attachment", Runnable {
                org.junit.Assert.assertFalse(dialog.isShowing)
                events.add("delete")
            })
            dialog.setOnDismissListener { events.add("dismiss") }
            dialog.show()
            dialog.showBitmap(Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888))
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
    fun archivePreviewLoadsWithoutCreatingADeleteActionOrInvokingClose() {
        val bitmap = mutableStateOf<Bitmap?>(null)
        var closed = 0
        compose.setContent {
            YoloTheme { ImagePreviewScreen("Archive", bitmap.value, 200.dp, { closed++ }, null) }
        }
        compose.onNodeWithContentDescription("Bildvorschau schließen").assertIsDisplayed()
        compose.onNodeWithContentDescription("Bildvorschau: Archive").assertDoesNotExist()
        compose.onNodeWithContentDescription("Bild entfernen: Archive").assertDoesNotExist()
        compose.runOnIdle {
            bitmap.value = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)
        }
        compose.onNodeWithContentDescription("Bildvorschau: Archive").assertIsDisplayed()
        compose.runOnIdle { assertEquals(0, closed) }
        compose.onNodeWithContentDescription("Bildvorschau schließen").performClick()
        compose.runOnIdle { assertEquals(1, closed) }
    }

    @Test
    fun attachmentDeletionRemainsExplicitDuringLoadingAndAfterRecomposition() {
        val bitmap = mutableStateOf<Bitmap?>(null)
        var removed = 0
        var closed = 0
        compose.setContent {
            YoloTheme { ImagePreviewScreen("Draft", bitmap.value, 200.dp, { closed++ }, { removed++ }) }
        }
        compose.onNodeWithContentDescription("Bild entfernen: Draft").assertIsDisplayed()
        compose.runOnIdle { bitmap.value = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888) }
        compose.onNodeWithContentDescription("Bildvorschau: Draft").assertIsDisplayed()
        compose.runOnIdle { assertEquals(0, removed); assertEquals(0, closed) }
        compose.onNodeWithContentDescription("Bild entfernen: Draft").performClick()
        compose.runOnIdle { assertEquals(1, removed); assertEquals(0, closed) }
    }
}
