package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class OpenCodeActivityScrollComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun openingActivityRevealsItsEndInsteadOfTheTranscriptTailWithComposedOutput() {
        lateinit var viewport: ConversationViewport
        lateinit var rows: LinearLayout
        compose.setContent {
            Box(Modifier.width(360.dp).height(300.dp)) {
                AndroidView(
                    factory = { context ->
                        ConversationViewport(context).apply {
                            viewport = this
                            rows =
                                LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
                            scroll.addView(rows)
                            OpenCodeTranscript(rows).apply {
                                append(
                                    JSONObject()
                                        .put("type", "shell")
                                        .put("id", "tool")
                                        .put("command", "check")
                                        .put(
                                            "output",
                                            JSONObject()
                                                .put(
                                                    "output",
                                                    "Tool output line\n".repeat(45) +
                                                        "End of tool output",
                                                ),
                                        )
                                )
                                append(
                                    JSONObject()
                                        .put("type", "assistant")
                                        .put("id", "later")
                                        .put("text", "Later message")
                                )
                                finish(false)
                            }
                        }
                    }
                )
            }
        }
        lateinit var disclosure: String
        compose.runOnIdle {
            assertEquals(0, viewport.scroll.scrollY)
            disclosure = (rows.getChildAt(0) as TranscriptDisclosure).state().description()
        }
        compose.onNodeWithContentDescription(disclosure).performClick()
        compose.waitUntil(5_000) { viewport.scroll.scrollY > 0 }
        compose.runOnIdle {
            val group = rows.getChildAt(0)
            assertEquals(
                group.bottom,
                viewport.scroll.scrollY + viewport.scroll.height - viewport.scroll.paddingBottom,
            )
            assertTrue(viewport.scroll.canScrollVertically(1))
        }
    }
}
