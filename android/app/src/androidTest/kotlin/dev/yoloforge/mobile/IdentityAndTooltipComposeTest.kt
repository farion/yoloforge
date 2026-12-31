package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.widget.LinearLayout
import android.widget.TextView
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class IdentityAndTooltipComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun headerWithoutUploadedLogoDisplaysProjectInitialInsteadOfKey() {
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).also {
                        FactoryStyle.projectIdentity(
                            it,
                            null,
                            "  No Cause",
                            "KEY",
                            "Projektübersicht",
                        )
                    }
                }
            )
        }
        compose.onNodeWithContentDescription("Projektlogo:   No Cause").assertExists()
        compose.onNodeWithText("N", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("KEY").assertDoesNotExist()
    }

    @Test
    fun headerSlotUsesTheOriginalLogoPixelsAndDoesNotAlsoDisplayTheAbbreviation() {
        val bitmap =
            Bitmap.createBitmap(128, 128, Bitmap.Config.ARGB_8888).apply {
                eraseColor(0xff1267a9.toInt())
            }
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).also {
                        FactoryStyle.projectIdentity(
                            it,
                            bitmap,
                            "Projekt",
                            "PRJ",
                            "Projektübersicht",
                        )
                    }
                }
            )
        }
        val pixels =
            compose
                .onNodeWithContentDescription("Projektlogo: Projekt")
                .captureToImage()
                .toPixelMap()
        assertEquals(0xff1267a9.toInt(), pixels[pixels.width / 2, pixels.height / 2].toArgb())
        compose.onNodeWithText("PRJ").assertDoesNotExist()
    }

    @Test
    fun structuredContentKeepsHeadingsBoldAndUnknownMarkupAsFullLiteralText() {
        val info =
            InfoTooltip("Title", "**literal**")
                .section("Details", "first\n\nlast")
                .section("Status", "Ready")
        compose.setContent { YoloTheme { InfoTooltipScreen(info) } }
        for (text in listOf("Title", "Details", "Status")) {
            val layouts = ArrayList<TextLayoutResult>()
            compose.onNodeWithText(text).performSemanticsAction(
                SemanticsActions.GetTextLayoutResult
            ) {
                it(layouts)
            }
            assertEquals(FontWeight.Bold, layouts.single().layoutInput.style.fontWeight)
        }
        compose.onNodeWithText("**literal**").assertExists()
        compose.onNodeWithText("first\n\nlast").assertExists()
        compose.onNodeWithText("Ready").assertExists()
    }

    @Test
    fun nativePopupAnchorSuppliesOwnersBeforeComposeMeasurementAndDismissesOnDetach() {
        var attached by mutableStateOf(true)
        lateinit var anchor: TextView
        val info =
            InfoTooltip(
                "Popup title",
                "Popup body",
                emptyList(),
                InfoTooltip.Component(
                    "Online",
                    FactoryStyle.GREEN,
                    "Synchron",
                    listOf("RAM 358 MiB"),
                    "",
                    "",
                ),
            )
        compose.setContent {
            if (attached)
                AndroidView(
                    factory = { context ->
                        TextView(context).also {
                            anchor = it
                            it.text = "Anchor"
                            FactoryStyle.infoTooltip(it, info)
                        }
                    }
                )
        }
        compose.runOnIdle { assertTrue(anchor.performLongClick()) }
        compose.onNodeWithText("Popup title").assertExists()
        compose.onNodeWithText("RAM 358 MiB").assertExists()
        compose.runOnIdle { attached = false }
        compose.onNodeWithText("Popup title").assertDoesNotExist()
    }
}
