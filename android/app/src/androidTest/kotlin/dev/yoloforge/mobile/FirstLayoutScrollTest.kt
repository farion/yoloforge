package dev.yoloforge.mobile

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
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.atomic.AtomicInteger

/** Multiple scroll/focus requests may wait while a session's controls are first mounted. */
@RunWith(AndroidJUnit4::class)
class FirstLayoutScrollTest {
    @get:Rule val compose = createComposeRule()

    @Test fun pendingScrollRequestsCompleteWhenSessionControlsGetTheirFirstLayout() {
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
            if (mounted) LazyRow(state = list) {
                items(3) { Text("Session $it", Modifier.width(160.dp)) }
            }
        }
        compose.waitForIdle()
        assertEquals(2, completed.get())
    }
}
