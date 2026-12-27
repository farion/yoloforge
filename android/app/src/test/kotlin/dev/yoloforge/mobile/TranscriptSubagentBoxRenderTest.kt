package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TranscriptSubagentBoxRenderTest {
    @get:Rule val compose = createComposeRule()

    @Test fun oneBoxContainsMetadataAndTheWholeReplyButNotTheParentAnswer() {
        val result = TranscriptSubagentResult.Result(listOf("kind" to "subagent", "sessionID" to "ses_one",
            "state" to "completed"), "**Seven tests passed**\n\nLast line")
        var title = ""
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(220.dp)) {
                    AndroidView(factory = {
                        title = it.getString(R.string.open_code_subagent_result)
                        TranscriptPanelView.subagent(it, result, null)
                    })
                    Text("Parent reply outside")
                }
            }
        }
        val box = compose.onNodeWithTag("subagent-result-box").fetchSemanticsNode().boundsInRoot
        for (text in listOf(title, result.metadata, "Seven tests passed", "Last line")) {
            val node = compose.onNodeWithText(text, substring = true)
            node.assertIsDisplayed()
            val bounds = node.fetchSemanticsNode().boundsInRoot
            assertTrue(box.left < bounds.left && bounds.right < box.right)
            assertTrue(box.top < bounds.top && bounds.bottom < box.bottom)
        }
        assertTrue(compose.onNodeWithText("Parent reply outside").fetchSemanticsNode().boundsInRoot.top >= box.bottom)
    }
}
