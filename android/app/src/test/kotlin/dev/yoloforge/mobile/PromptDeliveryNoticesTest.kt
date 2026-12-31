package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class PromptDeliveryNoticesTest {
    private fun snapshot(operation: String, error: String) =
        JSONObject()
            .put(
                "prompt_deliveries",
                JSONArray()
                    .put(
                        JSONObject()
                            .put("prompt_request_id", "request")
                            .put("operation_id", operation)
                            .put("error", error)
                    ),
            )

    @Test
    fun disconnectAndEmptySnapshotDoNotThrowOrReportFalseDeliveryErrors() {
        assertTrue(PromptDeliveryNotices.changed(snapshot("one", "failed"), null).isEmpty())
        assertTrue(PromptDeliveryNotices.changed(null, JSONObject()).isEmpty())
        assertTrue(PromptDeliveryNotices.changed(null, null).isEmpty())
    }

    @Test
    fun unchangedErrorsAreNotRepeatedAndNewOperationErrorsAreNotHidden() {
        val old = snapshot("one", "failed")
        assertEquals(listOf("failed"), PromptDeliveryNotices.changed(null, old))
        assertTrue(PromptDeliveryNotices.changed(old, snapshot("one", "failed")).isEmpty())
        assertEquals(
            listOf("failed"),
            PromptDeliveryNotices.changed(old, snapshot("two", "failed")),
        )
        assertEquals(
            listOf("new failure"),
            PromptDeliveryNotices.changed(old, snapshot("one", "new failure")),
        )
    }
}
