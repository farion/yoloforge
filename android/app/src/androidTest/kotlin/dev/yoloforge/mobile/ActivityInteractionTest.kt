package dev.yoloforge.mobile

import android.view.MotionEvent
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ActivityInteractionTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun edgeGestureCancelsTheChildOnceAndConsumesTheRestOfThatGesture() {
        compose.runOnIdle {
            val activity = compose.activity
            val root = FrameLayout(activity)
            activity.setContentView(root)
            val actions = ArrayList<Int>()
            var opens = 0
            val navigation =
                ActivityTouchNavigation(
                    activity,
                    { root },
                    { true },
                    { opens++ },
                    {
                        actions.add(it.actionMasked)
                        false
                    },
                )
            fun event(action: Int, x: Int, y: Int = 20): Boolean {
                val e =
                    MotionEvent.obtain(
                        0,
                        0,
                        action,
                        FactoryStyle.dp(activity, x).toFloat(),
                        FactoryStyle.dp(activity, y).toFloat(),
                        0,
                    )
                return try {
                    navigation.dispatch(e)
                } finally {
                    e.recycle()
                }
            }
            assertFalse(event(MotionEvent.ACTION_DOWN, 0))
            assertTrue(event(MotionEvent.ACTION_MOVE, 60))
            assertTrue(event(MotionEvent.ACTION_MOVE, 90))
            assertTrue(event(MotionEvent.ACTION_UP, 90))
            assertEquals(1, opens)
            assertEquals(listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_CANCEL), actions)
            assertFalse(event(MotionEvent.ACTION_DOWN, 200))
            assertFalse(event(MotionEvent.ACTION_UP, 200))
            assertEquals(
                listOf(
                    MotionEvent.ACTION_DOWN,
                    MotionEvent.ACTION_CANCEL,
                    MotionEvent.ACTION_DOWN,
                    MotionEvent.ACTION_UP,
                ),
                actions,
            )
        }
    }

    @Test
    fun unavailableVerticalAndMultitouchGesturesNeverOpenNavigation() {
        compose.runOnIdle {
            val activity = compose.activity
            val root = FrameLayout(activity)
            activity.setContentView(root)
            var available = false
            var opens = 0
            val navigation =
                ActivityTouchNavigation(activity, { root }, { available }, { opens++ }, { false })
            fun event(action: Int, x: Int, y: Int) {
                val e =
                    MotionEvent.obtain(
                        0,
                        0,
                        action,
                        FactoryStyle.dp(activity, x).toFloat(),
                        FactoryStyle.dp(activity, y).toFloat(),
                        0,
                    )
                try {
                    assertFalse(navigation.dispatch(e))
                } finally {
                    e.recycle()
                }
            }
            event(MotionEvent.ACTION_DOWN, 0, 0)
            event(MotionEvent.ACTION_MOVE, 60, 0)
            available = true
            event(MotionEvent.ACTION_DOWN, 0, 0)
            event(MotionEvent.ACTION_MOVE, 10, 70)
            event(MotionEvent.ACTION_MOVE, 100, 70)
            event(MotionEvent.ACTION_DOWN, 0, 0)
            event(MotionEvent.ACTION_POINTER_DOWN, 0, 0)
            event(MotionEvent.ACTION_MOVE, 60, 0)
            assertEquals(0, opens)
        }
    }

    @Test
    fun drawerBackHasPriorityAndClosingItRestoresTheDetailCallback() {
        compose.runOnIdle {
            val events = ArrayList<String>()
            lateinit var navigation: ActivityBackNavigation
            navigation =
                ActivityBackNavigation(compose.activity) {
                    events.add("drawer")
                    navigation.drawer(false)
                }
            try {
                navigation.detail { events.add("detail") }
                assertTrue(navigation.hasDetail())
                navigation.drawer(true)
                compose.activity.onBackPressedDispatcher.onBackPressed()
                compose.activity.onBackPressedDispatcher.onBackPressed()
                assertEquals(listOf("drawer", "detail"), events)
                navigation.detail(null)
                assertFalse(navigation.hasDetail())
            } finally {
                navigation.close()
            }
        }
    }
}
