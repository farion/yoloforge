package dev.yoloforge.mobile

import android.view.Gravity
import android.widget.LinearLayout
import android.widget.FrameLayout
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.unit.dp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Exercise the real wrap-content ComposeView/native footer boundary, not just a Compose Row. */
class ChatComposerLayoutTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun nativeStartPanelDoesNotStretchTheThreeControlsAcrossTheViewport() {
        compose.setContent {
            AndroidView(modifier = Modifier.width(280.dp).height(500.dp), factory = { context ->
                FrameLayout(context).apply {
                    val panel = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
                    ChatStartOptionsView.create(
                        panel, listOf("Laptop"), 0, false, listOf("Default Modell"), 0, {}, {},
                    )
                    addView(panel, FrameLayout.LayoutParams(-1, -2, Gravity.CENTER))
                }
            })
        }
        val runner = compose.onNodeWithContentDescription("Runner").assertIsDisplayed().fetchSemanticsNode().boundsInRoot
        val model = compose.onNodeWithContentDescription("Modell").assertIsDisplayed().fetchSemanticsNode().boundsInRoot
        val mcps = compose.onNodeWithContentDescription("MCPs").assertIsDisplayed().fetchSemanticsNode().boundsInRoot
        val gap = with(compose.density) { 8.dp.toPx() }
        assertEquals(gap, model.top - runner.bottom, 1f)
        assertEquals(gap, mcps.top - model.bottom, 1f)
        assertEquals(with(compose.density) { 160.dp.toPx() }, mcps.bottom - runner.top, 1f)
    }

    @Test
    fun footerKeepsAttachmentAndSendAtTheRightBesideStatus() {
        val calls = mutableListOf<String>()
        lateinit var footer: LinearLayout
        compose.setContent {
            AndroidView(factory = { context ->
                LinearLayout(context).apply {
                    orientation = LinearLayout.VERTICAL
                    footer = LinearLayout(context).apply {
                        gravity = Gravity.END or Gravity.CENTER_VERTICAL
                        addView(ComposeView(context).apply {
                            setContent { YoloTheme { Text("Bereit") } }
                        }, LinearLayout.LayoutParams(0, -2, 1f))
                        addView(ComposeView(context).apply {
                            setContent {
                                YoloTheme {
                                    ComposerActions(ComposerUiState(), { calls.add(it) }, { calls.add("attach") })
                                }
                            }
                        }, LinearLayout.LayoutParams(-2, -2))
                    }
                    addView(footer, LinearLayout.LayoutParams(-1, -2))
                }
            })
        }
        val attachment = compose.onNodeWithContentDescription("Bilder und Dateien hinzufügen").assertIsDisplayed()
        val send = compose.onNodeWithContentDescription("Prompt senden").assertIsDisplayed()
        val status = compose.onNodeWithText("Bereit").assertIsDisplayed().fetchSemanticsNode().boundsInWindow
        val sendBounds = send.fetchSemanticsNode().boundsInWindow
        val attachBounds = attachment.fetchSemanticsNode().boundsInWindow
        compose.runOnIdle {
            val location = IntArray(2)
            footer.getLocationInWindow(location)
            assertTrue(status.right <= attachBounds.left)
            assertEquals((location[0] + footer.width).toFloat(), sendBounds.right, 1f)
            assertEquals(status.center.y, sendBounds.center.y, 1f)
        }
        attachment.performClick()
        send.performClick()
        compose.runOnIdle { assertEquals(listOf("attach", "queue"), calls) }
    }

    @Test
    fun darkThemeSuppliesReadableIconsLabelsAndPrimaryButtonText() {
        compose.setContent {
            YoloTheme {
                assertEquals(Color(FactoryStyle.TEXT), LocalContentColor.current)
                assertEquals(Color(FactoryStyle.TEXT), MaterialTheme.colorScheme.onPrimary)
                Text("Helle Inhalte")
            }
        }
        compose.onNodeWithText("Helle Inhalte").assertIsDisplayed()
    }
}
