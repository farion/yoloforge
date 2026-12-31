package dev.yoloforge.mobile

import android.widget.TextView
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.doOnLayout
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Multiple scroll/focus requests may wait while a session's controls are first mounted. */
@RunWith(AndroidJUnit4::class)
class FirstLayoutScrollTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun pendingScrollRequestsCompleteWhenSessionControlsGetTheirFirstLayout() {
        val completed = AtomicInteger()
        compose.setContent {
            val list = rememberLazyListState()
            var mounted by remember { mutableStateOf(false) }
            LaunchedEffect(Unit) {
                coroutineScope {
                    // Queue both requests before mounting: no frame timing or sleeps.
                    repeat(2) {
                        launch(Dispatchers.Main.immediate, start = CoroutineStart.UNDISPATCHED) {
                            list.scrollToItem(0)
                            completed.incrementAndGet()
                        }
                    }
                    mounted = true
                }
            }
            if (mounted)
                LazyRow(state = list) { items(3) { Text("Session $it", Modifier.width(160.dp)) } }
        }
        compose.waitForIdle()
        assertEquals(2, completed.get())
    }

    @Test
    fun overflowOpensWhileSessionScrollRequestsAwaitTheirFirstLayout() {
        val completed = AtomicInteger()
        var actions = 0
        lateinit var anchor: TextView
        compose.setContent {
            val list = rememberLazyListState()
            var mounted by remember { mutableStateOf(false) }
            Column {
                Row(Modifier.fillMaxWidth()) {
                    Spacer(Modifier.weight(1f))
                    AndroidView(
                        factory = {
                            TextView(it).apply {
                                text = "⋮"
                                anchor = this
                            }
                        }
                    )
                }
                if (mounted)
                    LazyRow(state = list) {
                        items(3) { Text("Session $it", Modifier.width(160.dp)) }
                    }
            }
            LaunchedEffect(Unit) {
                suspendCancellableCoroutine<Unit> { continuation ->
                    anchor.doOnLayout { if (continuation.isActive) continuation.resume(Unit) }
                }
                coroutineScope {
                    // Before Compose 1.10, resuming the first waiter removed an entry from
                    // the very list still being iterated by onGloballyPositioned.
                    repeat(2) {
                        launch(Dispatchers.Main.immediate, start = CoroutineStart.UNDISPATCHED) {
                            list.scrollToItem(0)
                            completed.incrementAndGet()
                        }
                    }
                    check(anchor.isAttachedToWindow)
                    OverflowMenu.open(anchor) { it.action("Execute") { actions++ } }
                    mounted = true
                }
            }
        }
        compose.waitForIdle()
        assertEquals(2, completed.get())
        compose.onNodeWithText("Execute").performClick().assertDoesNotExist()
        compose.runOnIdle { assertEquals(1, actions) }
    }
}
