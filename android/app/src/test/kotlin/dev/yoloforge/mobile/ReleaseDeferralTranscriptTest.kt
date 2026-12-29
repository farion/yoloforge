package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ReleaseDeferralTranscriptTest {
    private fun actions(view: View): List<TranscriptActionView> {
        if (view is TranscriptActionView) return listOf(view)
        if (view !is ViewGroup) return emptyList()
        return (0 until view.childCount).flatMap { actions(view.getChildAt(it)) }
    }

    @Test fun releaseOfferHasTwoLinksAndDeferralOffersOnlyOptionalArchiving() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val text = "Bereit.\n\n[Release vorbereiten](yoloforge://direct/release)"
        val message = JSONObject().put("type", "assistant").put("finish", "stop").put("text", text)
        val action = requireNotNull(DirectAction.parse(text))
        var calls = 0
        val callback = Runnable { calls++ }
        for (deferred in listOf(false, true)) {
            val rows = LinearLayout(context)
            val renderer = OpenCodeTranscript(rows)
            renderer.append(message, action = action, openAction = callback,
                releaseDeferred = deferred, deferRelease = callback, archiveChat = callback)
            renderer.finish()
            val labels = actions(rows).map { it.text() }
            assertEquals(if (deferred) listOf("Chat archivieren")
                else listOf("Release vorbereiten", "Ich release später"), labels)
            assertEquals(0, calls)
            assertEquals(text, message.getString("text"))
        }
    }
}
