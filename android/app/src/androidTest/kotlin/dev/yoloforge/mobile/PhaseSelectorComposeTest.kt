package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class PhaseSelectorComposeTest {
    @get:Rule val compose = createAndroidComposeRule<androidx.activity.ComponentActivity>()

    @Test
    fun intentPhaseMenuOpensFromNativeHeaderWithIdleAndActiveAgents() {
        val opens = ArrayList<String>()
        compose.runOnUiThread {
            val context = compose.activity
            compose.activity.setContentView(
                android.widget.LinearLayout(context).apply {
                    orientation = android.widget.LinearLayout.VERTICAL
                    addView(
                        PhaseSelectorView(context, PhaseStatusState()).apply {
                            render(
                                listOf(
                                    PhaseSelectorView.Entry(
                                        "Intent",
                                        R.drawable.ic_lightbulb,
                                        FactoryStyle.BLUE,
                                        true,
                                        { opens.add("Intent") },
                                        emptyList(),
                                    ),
                                    PhaseSelectorView.Entry(
                                        "Orchestrator",
                                        0,
                                        FactoryStyle.MUTED,
                                        false,
                                        null,
                                        emptyList(),
                                    ),
                                    PhaseSelectorView.Entry(
                                        "Implementer",
                                        R.drawable.ic_gear_six,
                                        FactoryStyle.BLUE,
                                        false,
                                        { opens.add("Implementer") },
                                        emptyList(),
                                    ),
                                    PhaseSelectorView.Entry(
                                        "Review",
                                        0,
                                        FactoryStyle.MUTED,
                                        false,
                                        null,
                                        emptyList(),
                                    ),
                                    PhaseSelectorView.Entry(
                                        "Integrator",
                                        R.drawable.ic_clock,
                                        FactoryStyle.AMBER,
                                        false,
                                        null,
                                        emptyList(),
                                    ),
                                )
                            )
                        }
                    )
                }
            )
        }
        compose.onNodeWithContentDescription("Ansicht auswählen: Intent").performTouchInput {
            click()
        }
        compose.onNodeWithText("Orchestrator").assertExists()
        compose.onNodeWithText("Review").assertExists()
        compose.onNodeWithText("Integrator").assertExists()
        compose.onNodeWithText("Implementer").performClick()
        compose.runOnIdle { assertEquals(listOf("Implementer"), opens) }
    }

    @Test
    fun actionsAddedLaterStillPrecedeTheComposedOverflowAction() {
        val instrument = InstrumentationRegistry.getInstrumentation()
        instrument.runOnMainSync {
            val context = instrument.targetContext
            val header = android.widget.LinearLayout(context)
            val back =
                ActivityHeader.actionButton(context, R.drawable.ic_arrow_left, "Zurück", null)
            val menu = ActivityHeader.actionButton(context, R.drawable.ic_dots_three, "Menü", null)
            val later = ActivityHeader.actionButton(context, R.drawable.ic_plus, "Später", null)
            HeaderNavigation.addAction(header, back, false)
            HeaderNavigation.addAction(header, menu, true)
            HeaderNavigation.addAction(header, later, false)
            assertSame(back, header.getChildAt(0))
            assertSame(later, header.getChildAt(1))
            assertSame(menu, header.getChildAt(2))
        }
    }

    @Test
    fun narrowAndWideLargeFontLayoutsKeepBothHalvesSeparateAndTheOriginalSurfaceColors() {
        var width by mutableStateOf(240)
        val entry =
            PhaseSelectorView.Entry(
                "Implementer mit langem Titel",
                R.drawable.ic_lightbulb,
                FactoryStyle.BLUE,
                true,
                {},
                emptyList(),
            )
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(.5f, 2f)) {
                YoloTheme {
                    Box(Modifier.requiredWidth(width.dp)) {
                        PhaseSelectorScreen(
                            listOf(entry),
                            PhasePill(
                                "Warte auf Runner-Rückmeldung",
                                FactoryStyle.BLUE,
                                R.drawable.ic_gear_six,
                                true,
                            ),
                            {},
                        )
                    }
                }
            }
        }
        for (next in listOf(240, 320, 600)) {
            compose.runOnIdle { width = next }
            val root = compose.onNodeWithTag("phase-strip").fetchSemanticsNode().boundsInRoot
            val selection =
                compose.onNodeWithTag("phase-selector").fetchSemanticsNode().boundsInRoot
            val slot = compose.onNodeWithTag("phase-status-slot").fetchSemanticsNode().boundsInRoot
            val pill = compose.onNodeWithTag("phase-pill").fetchSemanticsNode().boundsInRoot
            assertTrue(selection.width <= root.width / 2)
            assertTrue(selection.right <= slot.left)
            assertEquals(slot.width, pill.width, 1f)
            assertEquals(selection.width - 4f, slot.width, 1f)
            compose.onNodeWithTag("phase-selector").assertHeightIsAtLeast(48.dp)
            assertTrue(selection.top - root.top >= 4f)
            assertTrue(root.bottom - selection.bottom >= 4f)
            compose.onNodeWithTag("phase-icon", useUnmergedTree = true).assertIsDisplayed()
            compose.onNodeWithTag("phase-caret", useUnmergedTree = true).assertIsDisplayed()
            val image =
                compose
                    .onNodeWithTag("phase-selector-surface", useUnmergedTree = true)
                    .captureToImage()
                    .toPixelMap()
            assertEquals(FactoryStyle.CELL, image[1, image.height / 2].toArgb())
        }
        assertTrue(
            android.graphics.Color.luminance(FactoryStyle.CELL) >
                android.graphics.Color.luminance(FactoryStyle.SHELL)
        )
    }

    @Test
    fun selectorHasSmallVerticalPaddingAndKeepsTheFullTouchTargetClickable() {
        var opens = 0
        val entry =
            PhaseSelectorView.Entry(
                "Orchestrator",
                R.drawable.ic_clock,
                FactoryStyle.BLUE,
                true,
                {},
                emptyList(),
            )
        compose.setContent {
            YoloTheme {
                PhaseSelectorScreen(
                    listOf(entry),
                    PhasePill("Eingereiht", FactoryStyle.BLUE, R.drawable.ic_clock, true),
                    { opens++ },
                )
            }
        }
        val selector = compose.onNodeWithTag("phase-selector")
        selector.assertHeightIsEqualTo(48.dp)
        val bounds = selector.fetchSemanticsNode().boundsInRoot
        val surface =
            compose
                .onNodeWithTag("phase-selector-surface", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        val label =
            compose
                .onNodeWithText("Orchestrator", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        val icon =
            compose
                .onNodeWithTag("phase-icon", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        val caret =
            compose
                .onNodeWithTag("phase-caret", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        val padding = with(compose.density) { 12.dp.toPx() }
        assertEquals(padding, icon.left - bounds.left, 1f)
        assertEquals(padding, bounds.right - caret.right, 1f)
        assertEquals(bounds.center.y, icon.center.y, 1f)
        val verticalPadding = with(compose.density) { 4.dp.toPx() }
        assertEquals(verticalPadding, label.top - surface.top, 1f)
        assertEquals(verticalPadding, surface.bottom - label.bottom, 1f)
        assertTrue(surface.height < bounds.height)
        assertEquals(bounds.center.y, surface.center.y, 1f)
        selector.performTouchInput { click(Offset(center.x, 1f)) }
        selector.performTouchInput { click(Offset(center.x, height - 1f)) }
        compose.runOnIdle { assertEquals(2, opens) }
    }

    @Test
    fun selectionAndAttemptsAreExplicitAndAnEmptySelectionDoesNotHideTheStatus() {
        val status = PhaseStatusState().apply { show("Bereit", FactoryStyle.GREEN) }
        lateinit var host: PhaseSelectorView
        val opens = ArrayList<String>()
        compose.setContent {
            AndroidView(
                factory = { context ->
                    PhaseSelectorView(context, status).also {
                        host = it
                        val attempt =
                            PhaseSelectorView.Entry(
                                "Versuch 1",
                                R.drawable.ic_clock,
                                FactoryStyle.BLUE,
                                false,
                                { opens.add("attempt") },
                                emptyList(),
                            )
                        it.render(
                            listOf(
                                PhaseSelectorView.Entry(
                                    "Implementer",
                                    R.drawable.ic_gear_six,
                                    FactoryStyle.BLUE,
                                    true,
                                    { opens.add("main") },
                                    listOf(attempt),
                                )
                            )
                        )
                    }
                }
            )
        }
        compose.runOnIdle { assertTrue(opens.isEmpty()) }
        compose.onNodeWithContentDescription("Ansicht auswählen: Implementer").performClick()
        compose.onNodeWithText("Implementer · Versuche").performClick()
        compose.onNodeWithText("Versuch 1").performClick()
        compose.runOnIdle {
            assertEquals(listOf("attempt"), opens)
            host.render(emptyList())
        }
        compose.onNodeWithContentDescription("Ansicht auswählen: Implementer").assertDoesNotExist()
        compose.onNodeWithText("Bereit").assertExists()
    }
}
