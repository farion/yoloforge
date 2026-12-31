package dev.yoloforge.mobile

import android.view.Gravity
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Exercise the real wrap-content ComposeView/native footer boundary, not just a Compose Row. */
class ChatComposerLayoutTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun nativeStartPanelDoesNotStretchTheThreeControlsAcrossTheViewport() {
        compose.setContent {
            AndroidView(
                modifier = Modifier.width(280.dp).height(500.dp),
                factory = { context ->
                    FrameLayout(context).apply {
                        val panel =
                            LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
                        ChatStartOptionsView.create(
                            panel,
                            listOf("Laptop"),
                            0,
                            false,
                            listOf("Default Modell"),
                            0,
                            {},
                            {},
                        )
                        addView(panel, FrameLayout.LayoutParams(-1, -2, Gravity.CENTER))
                    }
                },
            )
        }
        val runner =
            compose
                .onNodeWithContentDescription("Runner")
                .assertIsDisplayed()
                .fetchSemanticsNode()
                .boundsInRoot
        val model =
            compose
                .onNodeWithContentDescription("Modell")
                .assertIsDisplayed()
                .fetchSemanticsNode()
                .boundsInRoot
        val mcps =
            compose
                .onNodeWithContentDescription("MCPs")
                .assertIsDisplayed()
                .fetchSemanticsNode()
                .boundsInRoot
        val gap = with(compose.density) { 8.dp.toPx() }
        assertEquals(gap, model.top - runner.bottom, 1f)
        assertEquals(gap, mcps.top - model.bottom, 1f)
        assertEquals(with(compose.density) { 160.dp.toPx() }, mcps.bottom - runner.top, 1f)
    }

    @Test
    fun mobileFooterPlacesStatusAndDetailsAboveNavigationAttachmentAndBlueSplitSend() {
        val calls = mutableListOf<String>()
        lateinit var footer: LinearLayout
        compose.setContent {
            AndroidView(
                modifier = Modifier.width(320.dp),
                factory = { context ->
                    val editor =
                        SessionEditor(
                            context,
                            "",
                            "test",
                            "",
                            "/v1/directs/test/prompt",
                            mutableListOf(),
                            mutableListOf(),
                            { _, _, _, _ -> },
                            { calls.add("attach") },
                            { _, _ -> },
                            { _, _ -> },
                            { true },
                        )
                    editor.sendDelivery = { calls.add(it) }
                    editor.navigation(SessionFamilyNavigation(), {}, {}, {})
                    editor.action("Prompt senden", null, false)
                    footer = editor.footer
                    footer.addView(
                        ConversationActivityView(context).apply {
                            show(
                                ConversationActivityState(
                                    "Fertig",
                                    FactoryStyle.GREEN,
                                    "Modell · Runner",
                                    true,
                                    true,
                                )
                            )
                        },
                        0,
                        LinearLayout.LayoutParams(-1, -2),
                    )
                    editor.container
                },
            )
        }
        val attachment =
            compose
                .onNodeWithContentDescription("Bilder und Dateien hinzufügen")
                .assertIsDisplayed()
        val send = compose.onNodeWithContentDescription("Prompt senden").assertIsDisplayed()
        val status =
            compose.onNodeWithText("Fertig").assertIsDisplayed().fetchSemanticsNode().boundsInWindow
        val details =
            compose
                .onNodeWithText("Modell · Runner")
                .assertIsDisplayed()
                .fetchSemanticsNode()
                .boundsInWindow
        val agents =
            compose
                .onNodeWithTag("session-navigation-agents")
                .assertIsDisplayed()
                .fetchSemanticsNode()
                .boundsInWindow
        val shells =
            compose
                .onNodeWithTag("session-navigation-shells")
                .assertIsDisplayed()
                .fetchSemanticsNode()
                .boundsInWindow
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val menu =
            compose
                .onNodeWithContentDescription(context.getString(R.string.prompt_delivery_action))
                .assertIsDisplayed()
        val menuBounds = menu.fetchSemanticsNode().boundsInWindow
        val group = compose.onNodeWithTag("prompt-send-group").fetchSemanticsNode().boundsInWindow
        val sendBounds = send.fetchSemanticsNode().boundsInWindow
        val attachBounds = attachment.fetchSemanticsNode().boundsInWindow
        compose.runOnIdle {
            val location = IntArray(2)
            footer.getLocationInWindow(location)
            assertTrue(status.bottom <= agents.top)
            assertEquals(status.center.y, details.center.y, 1f)
            assertTrue(agents.right <= shells.left)
            assertTrue(shells.right <= attachBounds.left)
            assertTrue(attachBounds.right <= sendBounds.left)
            assertEquals(agents.center.y, sendBounds.center.y, 1f)
            assertEquals((location[0] + footer.width).toFloat(), group.right, 1f)
            assertTrue(sendBounds.right <= menuBounds.left)
            assertEquals(sendBounds.left, group.left, 1f)
            assertTrue(menuBounds.right <= group.right)
            assertEquals(sendBounds.center.y, menuBounds.center.y, 1f)
        }
        val bitmap = compose.onNodeWithTag("prompt-send-group").captureToImage().asAndroidBitmap()
        val inset = with(compose.density) { 8.dp.toPx().toInt() }
        assertEquals(
            Color(FactoryStyle.BLUE).toArgb(),
            bitmap.getPixel(bitmap.width - inset, bitmap.height - inset),
        )
        val actionsBitmap =
            compose.onNodeWithTag("prompt-actions").captureToImage().asAndroidBitmap()
        assertEquals(Color(FactoryStyle.CONTROL).toArgb(), actionsBitmap.getPixel(0, 0))
        assertNotEquals(Color(FactoryStyle.CELL).toArgb(), actionsBitmap.getPixel(0, 0))
        attachment.performClick()
        send.performClick()
        menu.performClick()
        compose.onNodeWithText(context.getString(R.string.prompt_delivery_steer)).performClick()
        compose.runOnIdle { assertEquals(listOf("attach", "queue", "steer"), calls) }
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
