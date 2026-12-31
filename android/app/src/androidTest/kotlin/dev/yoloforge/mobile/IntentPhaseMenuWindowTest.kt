package dev.yoloforge.mobile

import android.os.SystemClock
import android.view.MotionEvent
import android.view.ViewGroup
import android.view.inspector.WindowInspector
import androidx.compose.ui.platform.ComposeView
import androidx.lifecycle.findViewTreeLifecycleOwner
import androidx.savedstate.findViewTreeSavedStateRegistryOwner
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.filters.SdkSuppress
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** No Compose test rule: popup windows must use the production WindowRecomposerFactory. */
@RunWith(AndroidJUnit4::class)
@SdkSuppress(minSdkVersion = 29)
class IntentPhaseMenuWindowTest {
    @Test
    fun agentMenuOpensWithTheProductionWindowRecomposer() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            lateinit var selector: PhaseSelectorView
            var selected = false
            scenario.onActivity { activity ->
                selector =
                    PhaseSelectorView(activity, PhaseStatusState()).apply {
                        render(
                            listOf(
                                PhaseSelectorView.Entry(
                                    "Intent",
                                    R.drawable.ic_lightbulb,
                                    FactoryStyle.BLUE,
                                    true,
                                    {},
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
                                    { selected = true },
                                    emptyList(),
                                ),
                            )
                        )
                    }
                activity.setContentView(selector)
            }
            instrumentation.waitForIdleSync()
            val before = WindowInspector.getGlobalWindowViews().toSet()
            val position = IntArray(2)
            var x = 0f
            var y = 0f
            scenario.onActivity {
                selector.getLocationOnScreen(position)
                x = position[0] + selector.width / 4f
                y = position[1] + selector.height / 2f
            }
            tap(x, y)
            instrumentation.waitForIdleSync()
            assertTrue(
                "The agent menu must create and compose its popup window",
                WindowInspector.getGlobalWindowViews().any { it !in before && it.isShown },
            )
            scenario.onActivity { activity ->
                val popup =
                    WindowInspector.getGlobalWindowViews().first { it !in before && it.isShown }
                val content = popup.findViewById<ViewGroup>(android.R.id.content)
                assertSame(activity, content.findViewTreeLifecycleOwner())
                assertSame(activity, content.findViewTreeSavedStateRegistryOwner())
                assertTrue((content.getChildAt(0) as ComposeView).hasComposition)
                content.getLocationOnScreen(position)
                x = position[0] + content.width / 2f
                // Implementer is the last, 48dp-high menu row.
                y = position[1] + content.height - 24 * content.resources.displayMetrics.density
            }
            tap(x, y)
            instrumentation.waitForIdleSync()
            scenario.onActivity {
                assertTrue("Selecting an agent must invoke its action", selected)
                assertFalse(
                    "Selection must dismiss the popup",
                    WindowInspector.getGlobalWindowViews().any { it !in before && it.isShown },
                )
            }
        }
    }

    private fun tap(x: Float, y: Float) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val downTime = SystemClock.uptimeMillis()
        for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
            val event = MotionEvent.obtain(downTime, SystemClock.uptimeMillis(), action, x, y, 0)
            try {
                instrumentation.sendPointerSync(event)
            } finally {
                event.recycle()
            }
        }
    }
}
