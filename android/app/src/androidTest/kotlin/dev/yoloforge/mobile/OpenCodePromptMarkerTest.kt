package dev.yoloforge.mobile
import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.MUTED

import android.app.Instrumentation
import android.widget.LinearLayout
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class OpenCodePromptMarkerTest {
    @Test
    fun reportsOnlyAfterAddingABlueMarker() {
        val nativePrompt = JSONObject().put("type", "user").put("text", "Prompt")
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync(Runnable {
            val rows = LinearLayout(instrumentation.getTargetContext())
            val renderer = OpenCodeTranscript(rows)
            val reports = intArrayOf(0)
            val report = Runnable {
                val block = rows.getChildAt(rows.getChildCount() - 1) as TranscriptPromptView
                assertEquals(BLUE.toLong(), block.state().marker.toLong())
                assertSame(rows, block.getParent())
                reports[0]++

            }
            renderer.onBluePromptRendered(report)
            renderer.submittedPrompt("Prompt", MUTED)
            renderer.onBluePromptRendered(report)
            renderer.submittedPrompt("", BLUE)
            assertEquals(0, reports[0].toLong())

            renderer.onBluePromptRendered(report)
            renderer.submittedPrompt("Prompt", BLUE)
            renderer.onBluePromptRendered(report)
            renderer.append(nativePrompt)
            renderer.append(nativePrompt) // No callback leaked to the next row.
            assertEquals(2, reports[0].toLong())

        })
    }
}
