package dev.yoloforge.mobile

import android.view.View
import androidx.activity.ComponentActivity
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.*
import org.junit.Test

class LoadingChromeComposeTest {
    private val instrumentation
        get() = InstrumentationRegistry.getInstrumentation()

    @Test
    fun overlaysMeasureTheirContentOnFirstFrameAndAfterResizing() {
        ActivityScenario.launch(ComponentActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                val container = ActivityContainer(activity, true, false)
                container.frame.setPadding(5, 20, 5, 12)
                for (kind in ContentSkeleton.Kind.entries + listOf(null)) {
                    val overlay =
                        PageLoadingOverlay(
                            container.frame,
                            container.surface,
                            container.header,
                            null,
                            kind,
                        )
                    for ((width, height) in listOf(360 to 640, 960 to 440)) {
                        container.frame.measure(
                            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
                        )
                        container.frame.layout(0, 0, width, height)
                        assertEquals(container.surface.width, overlay.width)
                        assertEquals(container.surface.bottom, overlay.bottom)
                        assertEquals(
                            container.surface.top +
                                container.header.bottom +
                                FactoryStyle.dp(activity, 1),
                            overlay.top,
                        )
                        assertTrue(overlay.getChildAt(0).width > 0)
                        assertTrue(overlay.getChildAt(0).height > 0)
                    }
                    overlay.dismiss()
                }
            }
        }
    }

    @Test
    fun skeletonHasVisibleAnimatedPixelsAndNavigationWorksWhileLoading() {
        ActivityScenario.launch(ComponentActivity::class.java).use { scenario ->
            lateinit var overlay: PageLoadingOverlay
            lateinit var container: ActivityContainer
            var navigation = 0
            scenario.onActivity { activity ->
                container = ActivityContainer(activity, true, false)
                container.header.bind(
                    "Chats",
                    false,
                    ActivityHeaderActions(true, true, true),
                    null,
                    object : ActivityHeader.Actions {
                        override fun navigation() {
                            navigation++
                        }

                        override fun createChat() {}

                        override fun createIntent() {}

                        override fun refresh() {}
                    },
                )
                // Production order: overlay is installed before the first layout.
                overlay =
                    PageLoadingOverlay(
                        container.frame,
                        container.surface,
                        container.header,
                        container.header.navigation,
                        ContentSkeleton.Kind.CHATS,
                    )
            }
            awaitDraw(container.frame)
            val colors = mutableSetOf<Int>()
            repeat(4) {
                val location = IntArray(2)
                var sampleX = 0
                var sampleY = 0
                scenario.onActivity {
                    val skeleton = overlay.getChildAt(0)
                    assertTrue(skeleton.isShown)
                    assertTrue(skeleton.width > 0 && skeleton.height > 0)
                    skeleton.getLocationOnScreen(location)
                    sampleX = location[0] + FactoryStyle.dp(it, 48)
                    sampleY = location[1] + FactoryStyle.dp(it, 43)
                }
                // Compose uses hardware display lists; View.draw on a software
                // canvas does not capture those pixels.
                val bitmap = requireNotNull(instrumentation.uiAutomation.takeScreenshot())
                val color = bitmap.getPixel(sampleX, sampleY)
                assertNotEquals(bitmap.getPixel(location[0], location[1]), color)
                colors.add(color)
                bitmap.recycle()
                awaitDraw(container.frame, 300)
            }
            assertTrue("Skeleton tone must animate", colors.size > 1)
            scenario.onActivity {
                val menu = container.header.navigation as NavigationActionView
                assertNull(menu.loadingReason)
                menu.action()
                assertEquals(1, navigation)
                overlay.dismiss()
            }
        }
    }

    @Test
    fun chatTabChromeStaysAttachedWhenOnlyRowsEnterLoading() {
        ActivityScenario.launch(ComponentActivity::class.java).use { scenario ->
            lateinit var container: ActivityContainer
            lateinit var shell: ChatListShell
            scenario.onActivity {
                container = ActivityContainer(it, true, false)
                shell = ChatListShell(it) {}
                container.page.addView(shell.view)
                shell.filters(false, null)
                shell.rows.addView(View(it))
            }
            awaitDraw(container.frame)
            var top = 0
            scenario.onActivity {
                top = shell.filters.top
                shell.filters(true, null)
                shell.loading()
            }
            awaitDraw(container.frame)
            scenario.onActivity {
                assertSame(container.page, shell.view.parent)
                assertSame(shell.view, shell.filters.parent)
                assertEquals(top, shell.filters.top)
                assertTrue(shell.filters.isShown)
                assertTrue(shell.rows.getChildAt(0) is ContentSkeleton)
                assertTrue(shell.rows.top >= shell.filters.bottom)
            }
        }
    }

    private fun awaitDraw(view: View, delay: Long = 100) {
        val drawn = CountDownLatch(1)
        instrumentation.runOnMainSync {
            view.postDelayed({ view.postOnAnimation { drawn.countDown() } }, delay)
        }
        assertTrue("View frame timed out", drawn.await(5, TimeUnit.SECONDS))
        instrumentation.waitForIdleSync()
    }
}
