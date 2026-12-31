package dev.yoloforge.mobile

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FactoryHandoffReceiptTest {
    @Test
    fun deliveryOfTheFactoryConfirmationIsNotDeliveryToTheReviewer() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val q = JSONObject().put("answer", JSONObject().put("decision", "once"))
        val command =
            JSONObject()
                .put("state", "accepted")
                .put("agent_spec", JSONObject().put("role", "implementer"))
        for (state in listOf("pending", "answer_queued", "rejected", "unknown")) {
            q.put("state", state)
            assertEquals(
                context.getString(IntentFlow.factoryHandoffStatus(q)),
                IntentFlow.factoryHandoffReceipt(context, q, command, false),
            )
        }
        q.put("state", "answered")
        val target = context.getString(R.string.open_code_handoff_reviewer_via_factory)
        assertEquals(
            context.getString(R.string.open_code_handoff_preparing, target),
            IntentFlow.factoryHandoffReceipt(context, q, command, false),
        )
        command.put("state", "succeeded")
        assertEquals(
            context.getString(R.string.open_code_handoff_preparing, target),
            IntentFlow.factoryHandoffReceipt(context, q, command, false),
        )
        assertEquals(
            context.getString(R.string.open_code_handoff_to, target),
            IntentFlow.factoryHandoffReceipt(context, q, command, true),
        )
        q.put("answer", JSONObject().put("decision", "reject"))
        assertEquals(
            context.getString(R.string.open_code_handoff_postponed),
            IntentFlow.factoryHandoffReceipt(context, q, command, true),
        )
    }

    @Test
    fun formsAndOrdinaryPermissionsNeverBecomeFactoryHandoffs() {
        for ((kind, action) in listOf("form" to "factory_handoff", "permission" to "shell")) {
            val q =
                JSONObject()
                    .put("state", "answer_queued")
                    .put(
                        "external",
                        JSONObject()
                            .put("kind", kind)
                            .put("payload", JSONObject().put("action", action)),
                    )
            assertFalse(IntentFlow.factoryHandoff(q))
            assertTrue(IntentFlow.answerQueued(q))
        }
    }
}
