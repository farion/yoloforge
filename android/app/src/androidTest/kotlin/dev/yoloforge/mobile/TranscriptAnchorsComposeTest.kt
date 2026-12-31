package dev.yoloforge.mobile

import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import java.util.concurrent.atomic.AtomicBoolean
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptAnchorsComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun growingInputAboveOutputRestoresTheSameOutputPositionInTheNativeScrollHost() {
        val restored = AtomicBoolean(false)
        lateinit var scroll: ScrollView
        lateinit var sections: LinearLayout
        lateinit var input: TextView
        lateinit var hidden: TextView
        compose.setContent {
            Box(Modifier.width(320.dp).height(250.dp)) {
                AndroidView(
                    factory = { context ->
                        ScrollView(context).also { viewport ->
                            scroll = viewport
                            sections =
                                LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
                            input =
                                TextView(context).apply {
                                    tag = "input"
                                    text = "input"
                                }
                            hidden = TextView(context).apply { visibility = View.GONE }
                            sections.addView(hidden)
                            sections.addView(input, LinearLayout.LayoutParams(-1, 150))
                            sections.addView(
                                TextView(context).apply {
                                    tag = "output"
                                    text = "Full output"
                                },
                                LinearLayout.LayoutParams(-1, 2000),
                            )
                            viewport.addView(sections)
                        }
                    }
                )
            }
        }
        compose.runOnIdle { scroll.scrollTo(0, 220) }
        compose.runOnIdle {
            val anchor = TranscriptAnchors.capture(sections, scroll)!!
            assertEquals("output", anchor.key)
            input.layoutParams = input.layoutParams.apply { height += 100 }
            hidden.requestLayout()
            TranscriptAnchors.restore(
                sections,
                scroll,
                anchor,
                { true },
                {
                    assertEquals(
                        "Anchor must wait for the requested native layout",
                        250,
                        input.height,
                    )
                    restored.set(it)
                },
            )
        }
        compose.waitUntil(5_000) { restored.get() }
        compose.runOnIdle { assertEquals(320, scroll.scrollY) }
    }

    @Test
    fun expandedToolGroupsUseTheVisibleCallRatherThanTheGrowingGroupBoundary() {
        val restored = AtomicBoolean(false)
        lateinit var scroll: ScrollView
        lateinit var rows: LinearLayout
        lateinit var calls: LinearLayout
        compose.setContent {
            Box(Modifier.width(320.dp).height(250.dp)) {
                AndroidView(
                    factory = { context ->
                        ScrollView(context).also { viewport ->
                            scroll = viewport
                            rows =
                                LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
                            calls =
                                LinearLayout(context).apply {
                                    orientation = LinearLayout.VERTICAL
                                    tag = "group"
                                }
                            for (i in 0..10) calls.addView(
                                TextView(context).apply {
                                    text = "call $i"
                                    tag = "call/$i"
                                },
                                LinearLayout.LayoutParams(-1, 80),
                            )
                            rows.addView(calls)
                            viewport.addView(rows)
                        }
                    }
                )
            }
        }
        compose.runOnIdle { scroll.scrollTo(0, 200) }
        compose.runOnIdle {
            val anchor = TranscriptAnchors.capture(rows, scroll)!!
            assertEquals("call/2", anchor.key)
            calls.addView(
                TextView(scroll.context).apply {
                    text = "new call"
                    tag = "new"
                },
                0,
                LinearLayout.LayoutParams(-1, 80),
            )
            TranscriptAnchors.restore(
                rows,
                scroll,
                anchor,
                { true },
                {
                    assertEquals(
                        "Anchor must wait for the inserted call layout",
                        12 * 80,
                        calls.height,
                    )
                    restored.set(it)
                },
            )
        }
        compose.waitUntil(5_000) { restored.get() }
        compose.runOnIdle { assertEquals(280, scroll.scrollY) }
    }
}
