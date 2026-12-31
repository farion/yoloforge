package dev.yoloforge.mobile

import android.view.ViewGroup
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.descendants
import androidx.core.view.drawToBitmap
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class MobileSectionRenderTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun validationUsesAClickableFactoryRowWithSeparateStatusAndMonospaceHeading() {
        val title = "Validierung · Fehlgeschlagen"
        var clicks = 0
        lateinit var root: android.view.View
        compose.setContent {
            root = LocalView.current
            YoloTheme {
                FactoryTimelineActionScreen(
                    title,
                    running = false,
                    deterministic = true,
                    statusColor = FactoryStyle.RED,
                ) {
                    clicks++
                }
            }
        }
        compose
            .onNodeWithContentDescription("Deterministischer Schritt", useUnmergedTree = true)
            .assertIsDisplayed()
        val layouts = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText("Validierung", useUnmergedTree = true).performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) {
            it(layouts)
        }
        assertEquals(FontFamily.Monospace, layouts.single().layoutInput.style.fontFamily)
        val status =
            compose
                .onNodeWithText("Fehlgeschlagen", useUnmergedTree = true)
                .assertIsDisplayed()
                .fetchSemanticsNode()
                .boundsInRoot
        compose.runOnIdle {
            val bitmap = root.drawToBitmap()
            assertEquals(FactoryStyle.PANEL, bitmap.getPixel(1, status.center.y.toInt()))
            assertTrue(
                (status.left.toInt() until status.right.toInt()).any { x ->
                    bitmap.getPixel(x, status.center.y.toInt()) ==
                        FactoryStyle.pillFill(FactoryStyle.RED)
                }
            )
            assertEquals(0, clicks)
        }
        compose.onNodeWithContentDescription(title).performClick()
        compose.runOnIdle { assertEquals(1, clicks) }
    }

    @Test
    fun drawerDividersAreOneDpAboveEachHeadingExceptProject() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        val groups = listOf("PROJEKT", "FACTORY", "AI PROVIDER", "APP")
        val headings = mutableListOf<CollectionContent>()
        compose.setContent {
            AndroidView(
                factory = {
                    activity.backNavigation = ActivityBackNavigation(activity) {}
                    activity.frame = android.widget.FrameLayout(activity)
                    activity.surface = activity.column()
                    activity.online = false
                    activity.loadedView = ApiView(JSONObject("""{"snapshot":{}}"""), JSONObject())
                    activity.openFlyout()
                    headings.addAll(
                        requireNotNull(activity.flyout)
                            .descendants
                            .filterIsInstance<CollectionContent>()
                            .filter { it.textBlocks().singleOrNull() in groups }
                    )
                    activity.column().apply {
                        for (heading in headings) {
                            (heading.parent as ViewGroup).removeView(heading)
                            addView(heading)
                        }
                    }
                }
            )
        }
        groups.forEach { compose.onNodeWithText(it).assertIsDisplayed() }
        compose.runOnIdle {
            assertEquals(groups, headings.flatMap { it.textBlocks() })
            for ((index, heading) in headings.withIndex()) {
                val bitmap = heading.drawToBitmap()
                val lines =
                    (0 until bitmap.height).filter {
                        bitmap.getPixel(bitmap.width - 1, it) == FactoryStyle.LINE
                    }
                assertEquals(if (index == 0) emptyList() else listOf(16), lines)
                assertEquals(headings.first().height + if (index == 0) 0 else 18, heading.height)
            }
        }
    }

    @Test
    fun userActionAndFactoryRowsExposeDifferentAccessibleIconsAndColors() {
        lateinit var description: String
        lateinit var user: IntentHistoryActivityView
        compose.setContent {
            Column {
                AndroidView(
                    factory = {
                        description = it.getString(R.string.user_action_required)
                        IntentHistoryActivityView(it, "Antwort", color = FactoryStyle.PURPLE)
                            .also { row -> user = row }
                    }
                )
                AndroidView(factory = { IntentHistoryActivityView(it, "Status") })
            }
        }
        compose.onNodeWithContentDescription(description).assertIsDisplayed()
        compose.onNodeWithContentDescription("Factory").assertIsDisplayed()
        compose.runOnIdle {
            val bitmap = user.drawToBitmap()
            assertTrue(
                (0 until bitmap.height).any { y ->
                    (0 until bitmap.width).any { x -> bitmap.getPixel(x, y) == FactoryStyle.PURPLE }
                }
            )
        }
    }
}
