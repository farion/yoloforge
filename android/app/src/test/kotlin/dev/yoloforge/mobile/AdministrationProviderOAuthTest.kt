package dev.yoloforge.mobile

import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class AdministrationProviderOAuthTest {
    @Test
    fun droppedCompletionUsesReceiptInsteadOfIssuingAnotherCompletion() = runBlocking {
        ArchiveHttpFixture().use { http ->
            val access = "factory-openai-example"
            val path = "${providerOAuthPath(access)}/complete"
            http.reply(path, 503, """{"message":"Connection lost"}""")
            http.reply(
                "$path/attempt",
                json =
                    """{"attempt_id":"attempt","access_id":"$access","outcome":{"state":"completing"}}""",
            )
            http.reply(
                "$path/attempt",
                json =
                    """{"attempt_id":"attempt","access_id":"$access","outcome":{"connected":true}}""",
            )
            val model = AdministrationViewModel()
            model.bind(http.client)
            val result =
                model.completeProvider(access, "attempt", JsonPrimitive("private-code"))
                    as JsonObject
            assertTrue(result.settingsBoolean("connected"))
            assertEquals(1, http.count(path))
            assertEquals(2, http.count("$path/attempt"))
            val body = JSONObject(http.requests(path).single().body)
            assertEquals("attempt", body.getString("attempt_id"))
            assertEquals("private-code", body.getString("code"))
        }
    }

    @Test
    fun receiptForADifferentAttemptCannotConfirmLogin() = runBlocking {
        ArchiveHttpFixture().use { http ->
            val access = "factory-openai-example"
            val path = "${providerOAuthPath(access)}/complete"
            http.reply(path, 503, """{"message":"Connection lost"}""")
            http.reply(
                "$path/attempt",
                json =
                    """{"attempt_id":"other","access_id":"$access","outcome":{"connected":true}}""",
            )
            val model = AdministrationViewModel()
            model.bind(http.client)
            val failure =
                try {
                    model.completeProvider(access, "attempt")
                    null
                } catch (failure: IllegalArgumentException) {
                    failure
                }
            assertNotNull(failure)
            assertEquals(1, http.count(path))
        }
    }

    @Test
    fun rejectedCompletionDoesNotPollOrReportSuccess() = runBlocking {
        ArchiveHttpFixture().use { http ->
            val access = "factory-openai-example"
            val path = "${providerOAuthPath(access)}/complete"
            http.reply(path, 400, """{"message":"Code rejected"}""")
            val model = AdministrationViewModel()
            model.bind(http.client)
            val failure =
                try {
                    model.completeProvider(access, "attempt")
                    null
                } catch (failure: Api.HttpFailure) {
                    failure
                }
            assertEquals(400, failure?.status)
            assertEquals(0, http.count("$path/attempt"))
        }
    }
}
