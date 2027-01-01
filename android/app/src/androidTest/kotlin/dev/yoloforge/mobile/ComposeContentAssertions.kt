package dev.yoloforge.mobile

import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.filterToOne
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.isPopup
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import org.junit.Assert.assertEquals
import org.junit.rules.TestRule
import org.junit.runner.Description
import org.junit.runners.model.Statement

/** Allows existing Java acceptance tests to inspect migrated Compose content. */
class ComposeContentAssertions : TestRule {
    private val compose = createEmptyComposeRule()

    /** Isolated fixture for the still-used native action/overlay contracts, not the login UI. */
    fun nativeActionFixture(activity: MainActivity): android.view.View {
        lateinit var button: android.widget.Button
        val instrumentation =
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync {
            activity.page.removeAllViews()
            button = FactoryStyle.button(activity, "Testaktion", true)
            activity.page.addView(button, android.widget.LinearLayout.LayoutParams(-1, -2))
        }
        instrumentation.waitForIdleSync()
        return button
    }

    override fun apply(base: Statement, description: Description): Statement =
        compose.apply(base, description)

    fun waitForText(text: String) {
        compose.waitUntil(5_000) {
            compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithText(text).assertIsDisplayed()
    }

    fun waitForPopupText(text: String) {
        val popupText = androidx.compose.ui.test.hasText(text) and hasAnyAncestor(isPopup())
        compose.waitUntil(5_000) {
            compose.onAllNodes(popupText).fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNode(popupText).assertIsDisplayed()
    }

    fun clickText(text: String) {
        waitForText(text)
        compose.onNodeWithText(text).performClick()
    }

    fun confirmationBounds() =
        compose
            .onNodeWithTag("confirmation-dialog")
            .assertIsDisplayed()
            .fetchSemanticsNode()
            .boundsInWindow

    fun waitForTextContaining(fragment: String): IntArray {
        compose.waitUntil(5_000) {
            compose
                .onAllNodesWithText(fragment, substring = true)
                .fetchSemanticsNodes()
                .isNotEmpty()
        }
        val node =
            compose
                .onNodeWithText(fragment, substring = true)
                .assertIsDisplayed()
                .fetchSemanticsNode()
        val position = node.positionInWindow
        return intArrayOf(
            position.x.toInt(),
            position.y.toInt(),
            (position.x + node.size.width).toInt(),
            (position.y + node.size.height).toInt(),
        )
    }

    fun hasText(text: String): Boolean =
        compose
            .onAllNodesWithText(text)
            .fetchSemanticsNodes(atLeastOneRootRequired = false)
            .isNotEmpty()

    fun assertNoTextContaining(fragment: String) {
        compose.onNodeWithText(fragment, substring = true).assertDoesNotExist()
    }

    fun textBounds(text: String): IntArray {
        val node = compose.onNodeWithText(text).fetchSemanticsNode()
        val position = node.positionInWindow
        return intArrayOf(
            position.x.toInt(),
            position.y.toInt(),
            (position.x + node.size.width).toInt(),
            (position.y + node.size.height).toInt(),
        )
    }

    fun textCenterOnScreen(text: String, activity: android.app.Activity): IntArray {
        val bounds = textBounds(text)
        val offset = IntArray(2)
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().runOnMainSync {
            activity.window.decorView.getLocationOnScreen(offset)
        }
        return intArrayOf(
            (bounds[0] + bounds[2]) / 2 + offset[0],
            (bounds[1] + bounds[3]) / 2 + offset[1],
        )
    }

    fun textColor(text: String): Int =
        textColor(compose.onNodeWithText(text, useUnmergedTree = true))

    private fun textColor(node: androidx.compose.ui.test.SemanticsNodeInteraction): Int {
        val results = mutableListOf<TextLayoutResult>()
        node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(results) }
        return results.single().layoutInput.style.color.toArgb()
    }

    fun imageCenterColor(description: String): Int {
        compose.waitUntil(5_000) {
            compose
                .onAllNodesWithContentDescription(description, useUnmergedTree = true)
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .isNotEmpty()
        }
        val pixels =
            compose
                .onNodeWithContentDescription(description, useUnmergedTree = true)
                .captureToImage()
                .toPixelMap()
        return pixels[pixels.width / 2, pixels.height / 2].toArgb()
    }

    fun clickAction(description: String) {
        compose.onNodeWithContentDescription(description).performClick()
    }

    fun clickMigrated(label: String): Boolean {
        val text =
            compose
                .onAllNodesWithText(label)
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .filter { it.config.contains(SemanticsActions.OnClick) }
        if (text.size == 1) {
            compose.onAllNodesWithText(label).filterToOne(hasClickAction()).performClick()
            return true
        }
        val action =
            compose
                .onAllNodesWithContentDescription(label)
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .filter { it.config.contains(SemanticsActions.OnClick) }
        if (action.size == 1) {
            compose
                .onAllNodesWithContentDescription(label)
                .filterToOne(hasClickAction())
                .performClick()
            return true
        }
        return false
    }

    fun loadingOverlayPoint(activity: MainActivity): IntArray {
        val point = IntArray(2)
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val overlay = requireNotNull(activity.loading)
            overlay.getLocationOnScreen(point)
            // Hit the overlay itself, not the Compose spinner or an old drawer control.
            point[0] += FactoryStyle.dp(activity, 8)
            point[1] += FactoryStyle.dp(activity, 8)
        }
        return point
    }

    fun assertLoadingOverlayReason(activity: MainActivity, expected: String) {
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val overlay = requireNotNull(activity.loading) { "No loading overlay for: $expected" }
            assertEquals(expected, overlay.tooltipText?.toString())
            org.junit.Assert.assertFalse("Loading overlay must block input", overlay.isEnabled)
        }
    }

    fun awaitActivityInput(activity: android.app.Activity) {
        awaitWindowInput(activity.window.decorView)
    }

    fun awaitComposeIdle() = compose.waitForIdle()

    fun focusedWindow(): android.view.View {
        lateinit var window: android.view.View
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().runOnMainSync {
            window =
                android.view.inspector.WindowInspector.getGlobalWindowViews().first {
                    it.hasWindowFocus()
                }
        }
        return window
    }

    fun awaitWindowInput(window: android.view.View) {
        compose.waitForIdle()
        compose.waitUntil(5_000) {
            var ready = false
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().runOnMainSync {
                ready = window.hasWindowFocus()
            }
            ready
        }
    }

    fun hasAction(description: String): Boolean =
        compose
            .onAllNodesWithContentDescription(description)
            .fetchSemanticsNodes(atLeastOneRootRequired = false)
            .isNotEmpty()

    fun waitForActionReason(description: String, reason: String) {
        compose.waitUntil(12_000) {
            compose
                .onAllNodesWithContentDescription(description)
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .any {
                    it.config.contains(SemanticsProperties.StateDescription) &&
                        it.config[SemanticsProperties.StateDescription] == reason
                }
        }
        assertActionReason(description, reason)
    }

    fun assertNavigationCount(title: String, count: String) {
        compose.onNodeWithContentDescription(title).assert(androidx.compose.ui.test.hasText(count))
        val counter =
            compose.onNode(
                androidx.compose.ui.test.hasText(count) and
                    hasAnyAncestor(androidx.compose.ui.test.hasContentDescription(title)),
                useUnmergedTree = true,
            )
        assertEquals(android.graphics.Color.WHITE, textColor(counter))
    }

    fun assertTextBelow(first: String, second: String) {
        val before =
            compose.onNodeWithText(first, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        val after =
            compose.onNodeWithText(second, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        org.junit.Assert.assertTrue(after.top >= before.bottom)
    }

    fun assertPhaseGlyphsVisible() {
        compose.onNodeWithTag("phase-icon", useUnmergedTree = true).assertIsDisplayed()
        compose.onNodeWithTag("phase-caret", useUnmergedTree = true).assertIsDisplayed()
    }

    fun reattachAgentsRow(activity: MainActivity) {
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val menu = requireNotNull(activity.agentsMenuRow)
            val parent = menu.parent as android.view.ViewGroup
            val index = parent.indexOfChild(menu)
            parent.removeView(menu)
            parent.addView(menu, index)
        }
    }

    fun waitForNavigationCountAbsent(title: String, count: String) {
        compose.waitUntil(12_000) {
            compose
                .onAllNodesWithContentDescription(title)
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .none {
                    it.config.contains(SemanticsProperties.Text) &&
                        it.config[SemanticsProperties.Text].any { text -> text.text == count }
                }
        }
    }

    fun waitForAction(description: String) {
        compose.waitUntil(5_000) {
            compose.onAllNodesWithContentDescription(description).fetchSemanticsNodes().isNotEmpty()
        }
    }

    fun assertActionEnabled(description: String, enabled: Boolean) {
        val node = compose.onNodeWithContentDescription(description)
        if (enabled) node.assertIsEnabled() else node.assertIsNotEnabled()
    }

    fun assertActionReason(description: String, reason: String) {
        assertEquals(
            reason,
            compose
                .onNodeWithContentDescription(description)
                .fetchSemanticsNode()
                .config[SemanticsProperties.StateDescription],
        )
    }

    fun showActionTooltip(description: String) {
        compose.onNodeWithContentDescription(description).performTouchInput { longClick() }
    }

    fun taggedBounds(tag: String): IntArray {
        val node = compose.onNodeWithTag(tag).fetchSemanticsNode()
        val position = node.positionInWindow
        return intArrayOf(
            position.x.toInt(),
            position.y.toInt(),
            (position.x + node.size.width).toInt(),
            (position.y + node.size.height).toInt(),
        )
    }

    fun waitForInput() {
        compose.waitUntil(5_000) {
            compose
                .onAllNodesWithContentDescription("OpenCode-Prompt")
                .fetchSemanticsNodes()
                .isNotEmpty()
        }
    }

    fun replaceInput(text: String) {
        waitForInput()
        compose.onNodeWithContentDescription("OpenCode-Prompt").performTextReplacement(text)
    }

    fun inputText(): String {
        waitForInput()
        return compose
            .onNodeWithContentDescription("OpenCode-Prompt")
            .fetchSemanticsNode()
            .config[SemanticsProperties.EditableText]
            .text
    }

    fun inputId(): Int {
        waitForInput()
        return compose.onNodeWithContentDescription("OpenCode-Prompt").fetchSemanticsNode().id
    }

    fun assertInputEnabled(enabled: Boolean) = assertActionEnabled("OpenCode-Prompt", enabled)

    fun inputHeight(): Int {
        waitForInput()
        return compose
            .onNodeWithContentDescription("OpenCode-Prompt")
            .fetchSemanticsNode()
            .size
            .height
    }

    fun intentInputExists(): Boolean =
        compose
            .onAllNodesWithContentDescription("Was soll bearbeitet werden?")
            .fetchSemanticsNodes(atLeastOneRootRequired = false)
            .isNotEmpty()

    fun waitForIntentInput() {
        compose.waitUntil(5_000) { intentInputExists() }
    }

    fun intentInputId(): Int {
        waitForIntentInput()
        return compose
            .onNodeWithContentDescription("Was soll bearbeitet werden?")
            .fetchSemanticsNode()
            .id
    }

    fun intentText(): String {
        waitForIntentInput()
        return compose
            .onNodeWithContentDescription("Was soll bearbeitet werden?")
            .fetchSemanticsNode()
            .config[SemanticsProperties.EditableText]
            .text
    }

    fun replaceIntentInput(text: String) {
        waitForIntentInput()
        compose
            .onNodeWithContentDescription("Was soll bearbeitet werden?")
            .performTextReplacement(text)
    }

    fun waitForIntentDetach(id: Int) {
        compose.waitUntil(5_000) {
            compose
                .onAllNodesWithContentDescription("Was soll bearbeitet werden?")
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .none { it.id == id }
        }
    }

    fun hasEditable(description: String): Boolean =
        compose
            .onAllNodesWithContentDescription(description)
            .fetchSemanticsNodes(atLeastOneRootRequired = false)
            .any { it.config.contains(SemanticsActions.SetText) }

    fun replaceNamedInput(description: String, text: String) {
        compose.onNodeWithContentDescription(description).performTextReplacement(text)
    }

    fun submitNamedInput(description: String) {
        compose.onNodeWithContentDescription(description).performImeAction()
    }

    fun namedInputText(description: String): String =
        compose
            .onNodeWithContentDescription(description)
            .fetchSemanticsNode()
            .config[SemanticsProperties.EditableText]
            .text

    fun openLogin() {
        compose.waitUntil(20_000) {
            hasEditable("Factory-Adresse (HTTPS)") || hasText("Mit laufender Factory verbinden")
        }
        if (!hasEditable("Factory-Adresse (HTTPS)")) clickText("Mit laufender Factory verbinden")
        compose.waitUntil(20_000) { hasEditable("Factory-Adresse (HTTPS)") }
    }

    fun openProjectChooser() {
        compose.onNodeWithTag("project-chooser").performClick()
    }

    fun assertCollectionTabs(active: Int, labels: Array<String>) {
        val density =
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
                .targetContext
                .resources
                .displayMetrics
                .density
        val nodes = labels.map { compose.onNodeWithText(it).fetchSemanticsNode() }
        for ((index, node) in nodes.withIndex()) {
            assertEquals(index == active, node.config[SemanticsProperties.Selected])
            assertEquals(44f * density, node.boundsInRoot.height, 1f)
            // Equal-weight cells include their trailing gutter; semantics bounds do not.
            val firstCell =
                nodes.first().boundsInRoot.width + if (nodes.size > 1) 6f * density else 0f
            val cell = node.boundsInRoot.width + if (index < nodes.lastIndex) 6f * density else 0f
            assertEquals(firstCell, cell, 1f)
            assertEquals(
                if (index == active) FactoryStyle.TEXT else FactoryStyle.MUTED,
                textColor(labels[index]),
            )
            if (index > 0)
                assertEquals(
                    6f * density,
                    node.boundsInRoot.left - nodes[index - 1].boundsInRoot.right,
                    1f,
                )
        }
    }

    fun assertWorkCard(title: String, label: String, color: Int) {
        val card = compose.onNodeWithContentDescription(title)
        val pill = compose.onNodeWithText(label, useUnmergedTree = true).fetchSemanticsNode()
        val heading = compose.onNodeWithText(title, useUnmergedTree = true).fetchSemanticsNode()
        org.junit.Assert.assertTrue(pill.boundsInRoot.bottom <= heading.boundsInRoot.top)
        assertEquals(android.graphics.Color.WHITE, textColor(label))
        val pixels = card.captureToImage().toPixelMap()
        val density =
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
                .targetContext
                .resources
                .displayMetrics
                .density
        assertEquals(color, pixels[(1.5f * density).toInt(), pixels.height / 2].toArgb())
    }

    fun assertNavigationAddControls() {
        val intent = compose.onNodeWithText("+ Intent").fetchSemanticsNode().boundsInRoot
        val chat = compose.onNodeWithText("+ Chat").fetchSemanticsNode().boundsInRoot
        assertEquals(intent.width, chat.width, 1f)
        org.junit.Assert.assertTrue(intent.width > 0f)
        compose.onNodeWithText("+ Intent").assertIsEnabled()
        compose.onNodeWithText("+ Chat").assertIsEnabled()
        val density =
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
                .targetContext
                .resources
                .displayMetrics
                .density
        for ((label, row) in listOf("+ Intent" to "Intents", "+ Chat" to "Chats")) {
            val action = compose.onNodeWithText(label)
            val pixels = action.captureToImage().toPixelMap()
            org.junit.Assert.assertTrue(
                (0 until pixels.width).any { x ->
                    pixels[x, pixels.height / 2].toArgb() == FactoryStyle.PRIMARY
                }
            )
            val actionBounds = action.fetchSemanticsNode().boundsInRoot
            val rowBounds =
                compose.onNodeWithContentDescription(row).fetchSemanticsNode().boundsInRoot
            org.junit.Assert.assertTrue(actionBounds.left - rowBounds.right >= 12f * density - 1f)
        }
    }

    fun selectProject(name: String) {
        openProjectChooser()
        compose
            .onAllNodesWithText(name)
            .filterToOne(
                androidx.compose.ui.test.hasAnyAncestor(androidx.compose.ui.test.isPopup())
            )
            .performClick()
    }

    fun waitForProjectOption(name: String) {
        compose.waitUntil(5_000) {
            compose
                .onAllNodesWithText(name)
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .any { node ->
                    generateSequence(node.parent) { it.parent }
                        .any { it.config.contains(SemanticsProperties.IsPopup) }
                }
        }
    }

    fun assertProjectChooserLabel(name: String) {
        compose.onNodeWithTag("project-chooser").assert(androidx.compose.ui.test.hasText(name))
    }

    fun waitForProjectPopupClosed() {
        compose.waitUntil(5_000) {
            compose
                .onAllNodes(androidx.compose.ui.test.isPopup())
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .isEmpty()
        }
    }

    fun waitForActionEnabled(description: String, enabled: Boolean) {
        compose.waitUntil(20_000) {
            compose
                .onAllNodesWithContentDescription(description)
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .any { it.config.contains(SemanticsProperties.Disabled) != enabled }
        }
        assertActionEnabled(description, enabled)
    }

    fun waitForControl(description: String) {
        compose.waitUntil(5_000) {
            compose
                .onAllNodesWithContentDescription(description)
                .fetchSemanticsNodes(atLeastOneRootRequired = false)
                .isNotEmpty()
        }
        compose.onNodeWithContentDescription(description).assertIsDisplayed()
    }

    fun controlSize(description: String): IntArray {
        waitForControl(description)
        val size = compose.onNodeWithContentDescription(description).fetchSemanticsNode().size
        return intArrayOf(size.width, size.height)
    }

    fun assertControlAbsent(description: String) {
        compose.onNodeWithContentDescription(description).assertDoesNotExist()
    }
}
