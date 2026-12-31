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
    @Test
    fun resultUsesSavedMessageIdentityNotPromptText() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val rows = LinearLayout(context)
        val renderer = OpenCodeTranscript(rows)
        val chat =
            JSONObject()
                .put(
                    "follow_ups",
                    JSONObject()
                        .put(
                            "factory-result:msg_factory_1",
                            JSONObject().put("ticket_id", "one").put("title", "Fix"),
                        ),
                )
        for (id in listOf("msg_factory_1", "msg_factory_2")) {
            val message =
                JSONObject()
                    .put("id", id)
                    .put("type", "user")
                    .put("text", "Factory · Folge-Intent abgeschlossen\n\nÄnderung")
            renderer.append(
                message,
                followUp = { offer ->
                    DirectAction.created(chat, offer.key)?.let {
                        TranscriptActionView(context, it.title, {}, false)
                    }
                },
            )
        }
        renderer.finish()
        assertEquals(listOf("Fix"), actions(rows).map { it.text() })
        val prompts =
            (0 until rows.childCount).map(rows::getChildAt).filterIsInstance<TranscriptPromptView>()
        assertEquals(listOf(true, false), prompts.map { it.state().factoryOrder })
    }

    private fun actions(view: View): List<TranscriptActionView> {
        if (view is TranscriptActionView) return listOf(view)
        if (view !is ViewGroup) return emptyList()
        return (0 until view.childCount).flatMap { actions(view.getChildAt(it)) }
    }

    @Test
    fun everyFollowUpIsRenderedAtItsOwnPositionAcrossAnswers() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val rows = LinearLayout(context)
        val renderer = OpenCodeTranscript(rows)
        val link = "[Folge-Intent erstellen](yoloforge://direct/follow-up)"
        for (id in listOf("a", "b")) {
            val text = (0..2).joinToString("\n\n") { "$id-$it\n\n$link" }
            val message =
                JSONObject().put("type", "assistant").put("finish", "stop").put("text", text)
            renderer.append(
                message,
                id,
                followUp = { offer ->
                    TranscriptActionView(context, "${offer.key} ${offer.brief}", {}, false)
                },
            )
        }
        renderer.finish()
        assertEquals(
            listOf(
                "a#follow-up:0 a-0",
                "a#follow-up:1 a-1",
                "a a-2",
                "b#follow-up:0 b-0",
                "b#follow-up:1 b-1",
                "b b-2",
            ),
            actions(rows).map { it.text() },
        )
    }

    @Test
    fun releaseOfferHasTwoLinksAndDeferralOffersOnlyOptionalArchiving() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val text = "Bereit.\n\n[Release vorbereiten](yoloforge://direct/release)"
        val message = JSONObject().put("type", "assistant").put("finish", "stop").put("text", text)
        val action = requireNotNull(DirectAction.parse(text))
        var calls = 0
        val callback: () -> Unit = { calls++ }
        for (deferred in listOf(false, true)) {
            val rows = LinearLayout(context)
            val renderer = OpenCodeTranscript(rows)
            renderer.append(
                message,
                action = action,
                openAction = callback,
                releaseDeferred = deferred,
                deferRelease = callback,
                archiveChat = callback,
            )
            renderer.finish()
            val labels = actions(rows).map { it.text() }
            assertEquals(
                if (deferred) listOf("Chat archivieren")
                else listOf("Release vorbereiten", "Ich release später"),
                labels,
            )
            assertEquals(0, calls)
            assertEquals(text, message.getString("text"))
        }
    }
}
