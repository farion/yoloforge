package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.util.Base64
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.viewinterop.AndroidView
import java.io.ByteArrayOutputStream
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ClipboardImageComposerTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun longPressSelectsBothVariantsAndSendUsesExactlyTheVisibleSelection() {
        val bitmap = Bitmap.createBitmap(32, 32, Bitmap.Config.ARGB_8888)
        val output = ByteArrayOutputStream()
        assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, output))
        bitmap.recycle()
        val source = Base64.encodeToString(output.toByteArray(), Base64.NO_WRAP)
        val image =
            ClipboardImages.prepare(
                JSONObject().put("name", "source.png").put("mime", "image/png").put("data", source)
            )
        val jpeg = image.getString("data")
        val requests = mutableListOf<JSONObject>()
        lateinit var editor: SessionEditor
        compose.setContent {
            AndroidView(
                factory = { context ->
                    editor =
                        SessionEditor(
                            context,
                            "Image",
                            "draft",
                            "/v1/directs/test/prompt",
                            "/v1/directs/test/prompt",
                            mutableListOf(image),
                            mutableListOf(),
                            { _, _, _, _ -> },
                            {},
                            { _, _ -> },
                            { _, _ -> },
                            { false },
                        )
                    editor.action("Prompt senden", null, false)
                    editor.sendDelivery = { requests.add(editor.promptBody(editor.text())) }
                    editor.container
                }
            )
        }
        fun send(name: String, mime: String, data: String) {
            compose.onNodeWithContentDescription("Prompt senden").performClick()
            compose.runOnIdle {
                val sent = requests.last().getJSONArray("images").getJSONObject(0)
                assertEquals(3, sent.length())
                assertEquals(name, sent.getString("name"))
                assertEquals(mime, sent.getString("mime"))
                assertEquals(data, sent.getString("data"))
            }
        }
        send("clipboard.jpg", "image/jpeg", jpeg)
        repeat(3) {
            compose
                .onNodeWithContentDescription("Bild vergrößern: clipboard.jpg")
                .performTouchInput { longClick() }
            compose.onNodeWithText("Original (PNG etc.)").performClick()
            send("clipboard.png", "image/png", source)
            compose
                .onNodeWithContentDescription("Bild vergrößern: clipboard.png")
                .performTouchInput { longClick() }
            compose.onNodeWithText("JPEG (compressed)").performClick()
            send("clipboard.jpg", "image/jpeg", jpeg)
        }
        compose.runOnIdle {
            editor.preparingClipboard(true)
            assertFalse(editor.sendEnabled())
            editor.preparingClipboard(false)
            assertTrue(editor.sendEnabled())
            editor.delivered("draft", requests.last())
            assertTrue(editor.images.isEmpty())
        }
    }
}
