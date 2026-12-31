package dev.yoloforge.mobile

import android.graphics.Bitmap
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import dev.yoloforge.mobile.IntentFlow.OverviewAttention
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ProjectChooserComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun missingLogosShowInitialsInTheTriggerAndUnselectedOptions() {
        var selected by mutableStateOf("one")
        val choices = listOf(ProjectChoice("one", "Erstes"), ProjectChoice("two", "Zweites"))
        compose.setContent {
            YoloTheme { ProjectChooserScreen(choices, selected, { true }, { selected = it }) }
        }
        compose.onNodeWithText("E", useUnmergedTree = true).assertExists()
        compose.onNodeWithTag("project-chooser").performClick()
        compose
            .onNodeWithContentDescription("Projektlogo: Zweites", useUnmergedTree = true)
            .assertExists()
        compose.onNodeWithText("Z", useUnmergedTree = true).assertExists()
        compose.onNodeWithTag("project-option-two").performClick()
        compose.onNodeWithTag("project-options").assertDoesNotExist()
        compose.onNodeWithText("Z", useUnmergedTree = true).assertExists()
    }

    @Test
    fun recompositionOpeningAndBackDoNotSelectButExplicitClickDoes() {
        var choices by
            mutableStateOf(listOf(ProjectChoice("one", "Erstes"), ProjectChoice("two", "Zweites")))
        val selected = ArrayList<String>()
        var opens = 0
        compose.setContent {
            YoloTheme {
                ProjectChooserScreen(
                    choices,
                    "one",
                    {
                        opens++
                        true
                    },
                    selected::add,
                )
            }
        }
        compose.runOnIdle {
            choices = choices.map { it.copy(attention = OverviewAttention.COMPLETED) }
            assertTrue(selected.isEmpty())
        }
        compose.onNodeWithTag("project-chooser").performClick()
        compose.onNodeWithTag("project-option-two").assertExists()
        InstrumentationRegistry.getInstrumentation()
            .sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK)
        compose.onNodeWithTag("project-option-two").assertDoesNotExist()
        compose.runOnIdle {
            assertTrue(selected.isEmpty())
            assertEquals(1, opens)
        }
        compose.onNodeWithTag("project-chooser").performClick()
        compose.onNodeWithTag("project-option-two").performClick()
        compose.runOnIdle { assertEquals(listOf("two"), selected) }
    }

    @Test
    fun emptyOptionsDisableSelectionAndClosingDrawerPreventsPopupOpening() {
        var choices by mutableStateOf(emptyList<ProjectChoice>())
        compose.setContent {
            YoloTheme {
                ProjectChooserScreen(choices, null, { false }, { fail("Unexpected selection") })
            }
        }
        compose.onNodeWithTag("project-chooser").assertIsNotEnabled()
        compose.runOnIdle { choices = listOf(ProjectChoice("one", "Erstes")) }
        compose.onNodeWithTag("project-chooser").performClick()
        compose.onNodeWithTag("project-option-one").assertDoesNotExist()
    }

    @Test
    fun dropdownKeepsOriginalLogoPixelsAttentionAndDisabledPlaceholder() {
        val logo =
            Bitmap.createBitmap(128, 128, Bitmap.Config.ARGB_8888).apply {
                eraseColor(0xff1267a9.toInt())
            }
        val choices = listOf(ProjectChoice("one", "Logo", logo, OverviewAttention.QUESTIONS))
        compose.setContent { YoloTheme { ProjectChooserScreen(choices, null, { true }, {}) } }
        compose.onNodeWithTag("project-chooser").performClick()
        compose.onNodeWithTag("project-placeholder").assertIsNotEnabled()
        val pixels =
            compose
                .onNodeWithContentDescription("Projektlogo: Logo", useUnmergedTree = true)
                .captureToImage()
                .toPixelMap()
        assertEquals(0xff1267a9.toInt(), pixels[pixels.width / 2, pixels.height / 2].toArgb())
        compose
            .onNodeWithContentDescription(OverviewAttention.QUESTIONS.hint, useUnmergedTree = true)
            .assertExists()
    }

    @Test
    fun dropdownIsWiderThanTheTriggerAndMissingLogosKeepTheirSlot() {
        val logo = Bitmap.createBitmap(24, 24, Bitmap.Config.ARGB_8888)
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(180.dp)) {
                    ProjectChooserScreen(
                        listOf(
                            ProjectChoice("one", "Mit Logo", logo),
                            ProjectChoice("two", "Ohne Logo"),
                        ),
                        "one",
                        { true },
                        {},
                    )
                }
            }
        }
        val trigger = compose.onNodeWithTag("project-chooser").fetchSemanticsNode().boundsInRoot
        compose.onNodeWithTag("project-chooser").performClick()
        val popup = compose.onNodeWithTag("project-options").fetchSemanticsNode().boundsInRoot
        assertTrue(popup.width > trigger.width)
        val withLogo =
            compose
                .onNodeWithTag("project-label-one", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        val withoutLogo =
            compose
                .onNodeWithTag("project-label-two", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        assertEquals(withLogo.left, withoutLogo.left, .5f)
        compose
            .onNodeWithContentDescription("Projektlogo: Ohne Logo", useUnmergedTree = true)
            .assertExists()
        compose.onNodeWithText("O", useUnmergedTree = true).assertExists()
    }
}
