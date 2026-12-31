package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.material3.Text
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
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
class GlbPreviewComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun longPressChoosesExternalViewerWithoutOpeningPreview() {
        val calls = mutableListOf<Pair<String, MediaAction>>()
        val links = MediaLinks { target, action -> calls.add(target to action) }
        lateinit var label: String
        compose.setContent {
            label = stringResource(R.string.preview_external)
            YoloTheme {
                TranscriptRichText(
                    TranscriptRichTextProjection.markdown("[Model](assets/model.glb)"),
                    links,
                )
            }
        }
        compose.onNodeWithText("Model").performTouchInput { longClick() }
        compose.onNodeWithText(label).performClick()
        compose.runOnIdle {
            assertEquals(listOf("assets/model.glb" to MediaAction.External), calls)
        }
        compose.onNodeWithText("Model").performTouchInput { click() }
        compose.runOnIdle { assertEquals(MediaAction.Preview, calls.last().second) }
    }

    @Test
    fun externalViewerReceivesReadOnlyContentUri() {
        val uri = android.net.Uri.parse("content://example.files/preview/model.glb")
        val intent = previewViewIntent(uri, "model/gltf-binary")
        assertEquals(android.content.Intent.ACTION_VIEW, intent.action)
        assertEquals(uri, intent.data)
        assertEquals("model/gltf-binary", intent.type)
        assertEquals(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION, intent.flags)
    }

    private fun context(): Context {
        lateinit var context: Context
        compose.setContent {
            context = LocalContext.current
            Text("Existing screen")
        }
        return compose.runOnIdle { context }
    }

    @Test
    fun glbMarkdownClickUsesTheFileDialogInsteadOfAnExternalBrowser() {
        var target: String? = null
        var models = 0
        var dialog: FilePreviewDialog? = null
        compose.setContent {
            val context = LocalContext.current
            YoloTheme {
                TranscriptRichText(
                    TranscriptRichTextProjection.markdown("[Model](assets/model.glb)")
                ) { path ->
                    target = path
                    dialog =
                        FilePreviewDialog(
                                context,
                                path,
                                { true },
                                { fail("Unexpected failure") },
                                model = { models++ },
                            )
                            .also {
                                it.show()
                                it.load {
                                    JSONObject()
                                        .put("status", "file")
                                        .put("name", "model.glb")
                                        .put("bytes", 100)
                                }
                            }
                }
            }
        }
        try {
            compose.onNodeWithText("Model").performTouchInput { click() }
            compose.waitUntil(5_000) { compose.runOnIdle { models == 1 } }
            assertEquals("assets/model.glb", target)
            compose.runOnIdle { assertFalse(dialog!!.isShowing) }
        } finally {
            compose.runOnIdle { dialog?.dismiss() }
        }
    }

    @Test
    fun readableGlbSelectsTheModelViewerButPermissionErrorsDoNot() {
        val context = context()
        var models = 0
        lateinit var dialog: FilePreviewDialog
        compose.runOnIdle {
            dialog =
                FilePreviewDialog(
                    context,
                    "assets/model.glb",
                    { true },
                    { fail("Unexpected failure") },
                    model = { models++ },
                )
            dialog.show()
            dialog.load {
                JSONObject().put("status", "file").put("name", "model.glb").put("bytes", 100)
            }
        }
        compose.waitUntil(5_000) { compose.runOnIdle { models == 1 } }
        compose.runOnIdle {
            assertFalse(dialog.isShowing)
            dialog =
                FilePreviewDialog(
                    context,
                    "assets/model.glb",
                    { true },
                    { fail("Unexpected failure") },
                    model = { models++ },
                )
            dialog.show()
            dialog.load { JSONObject().put("status", "file_unavailable") }
        }
        try {
            compose.waitUntil(5_000) {
                compose
                    .onAllNodesWithText(context.getString(R.string.open_code_file_unavailable))
                    .fetchSemanticsNodes()
                    .isNotEmpty()
            }
            compose
                .onNodeWithText(context.getString(R.string.open_code_file_unavailable))
                .assertIsDisplayed()
            assertEquals(1, models)
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun failedModelDownloadKeepsFullscreenAndOriginalFileActions() {
        val context = context()
        var saved = 0
        var shared = 0
        lateinit var dialog: GlbPreviewDialog
        compose.runOnIdle {
            dialog = GlbPreviewDialog(context, "model.glb", { true }, { saved++ }, { shared++ })
            dialog.show()
            dialog.load { throw java.io.IOException("download interrupted") }
        }
        try {
            val error = context.getString(R.string.glb_failed, "download interrupted")
            compose.waitUntil(5_000) {
                compose.onAllNodesWithText(error).fetchSemanticsNodes().isNotEmpty()
            }
            compose.onNodeWithText(error).assertIsDisplayed()
            compose.onNodeWithText(context.getString(R.string.preview_save)).performClick()
            compose.onNodeWithText(context.getString(R.string.preview_share)).performClick()
            compose.runOnIdle {
                assertEquals(1, saved)
                assertEquals(1, shared)
                assertEquals(-1, dialog.window!!.attributes.width)
                assertEquals(-1, dialog.window!!.attributes.height)
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }
}
