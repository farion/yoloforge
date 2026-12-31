package dev.yoloforge.mobile

import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class FullscreenDialogComposeTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun dialogHeaderShowsXAndUsesTheSameCloseAsSystemBack() {
        var closes = 0
        lateinit var navigation: ActivityBackNavigation
        compose.runOnIdle {
            val activity = compose.activity
            val close: () -> Unit = { closes++ }
            navigation = ActivityBackNavigation(activity) {}
            navigation.detail(close)
            val header = ActivityHeader(activity)
            header.bind(
                "Runner",
                false,
                ActivityHeaderActions(false, false, false),
                close,
                object : ActivityHeader.Actions {
                    override fun navigation() = Unit

                    override fun createChat() = Unit

                    override fun createIntent() = Unit

                    override fun refresh() = Unit
                },
                dialog = true,
            )
            assertEquals(R.drawable.ic_x, (header.back as NavigationActionView).icon)
            assertSame(header.back, header.navigation)
            activity.setContentView(header)
        }
        try {
            compose.onNodeWithContentDescription("Schließen").performClick()
            compose.runOnIdle {
                assertEquals(1, closes)
                compose.activity.onBackPressedDispatcher.onBackPressed()
                assertEquals(2, closes)
            }
        } finally {
            compose.runOnIdle { navigation.close() }
        }
    }

    @Test
    fun releaseDetailsWindowIsFullScreenAndClosesViaXAndSystemBack() {
        lateinit var dialog: OutputDialogWindow
        compose.runOnIdle {
            dialog =
                OutputDialogWindow(
                    compose.activity,
                    "Release",
                    "Release-Log schließen",
                    null,
                    fullScreen = true,
                )
            dialog.show()
            assertEquals(-1, dialog.window!!.attributes.width)
            assertEquals(-1, dialog.window!!.attributes.height)
        }
        try {
            compose.onNodeWithContentDescription("Release-Log schließen").performClick()
            compose.runOnIdle {
                assertFalse(dialog.isShowing)
                dialog.show()
                dialog.onBackPressedDispatcher.onBackPressed()
                assertFalse(dialog.isShowing)
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun releaseActionStaysBelowTheScrollingFormAtTheBottom() {
        lateinit var container: ActivityContainer
        lateinit var footer: CollectionContent
        compose.runOnIdle {
            container = ActivityContainer(compose.activity, true, false)
            container.page.addView(
                TextView(compose.activity).apply {
                    text = (1..100).joinToString("\n") { "Release-Feld $it" }
                }
            )
            footer =
                CollectionContent(compose.activity).apply {
                    show(listOf("Release starten")) { CollectionAction("Release starten") {} }
                }
            container.surface.addView(footer, LinearLayout.LayoutParams(-1, -2))
        }
        compose.onNodeWithText("Release starten").assertIsDisplayed()
        compose.runOnIdle {
            assertTrue(footer.height > 0)
            assertEquals(container.pageBody.bottom, footer.top)
            assertEquals(container.surface.height, footer.bottom)
        }
    }
}
