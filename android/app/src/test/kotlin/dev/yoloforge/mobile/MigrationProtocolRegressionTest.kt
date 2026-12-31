package dev.yoloforge.mobile

import java.io.IOException
import javax.net.ssl.SSLException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** Offline contracts for boundaries that must remain stable during mixed Java/Kotlin operation. */
class MigrationProtocolRegressionTest {
    @Test
    fun signInRetriesTransientFailuresButNeverRejectedCredentialsOrTlsErrors() {
        assertTrue(Api.retrySignIn(IOException("connection interrupted")))
        assertFalse(Api.retrySignIn(SSLException("certificate rejected")))
        for (status in listOf(408, 429, 500, 503)) {
            assertTrue(Api.retrySignIn(Api.HttpFailure(status, "temporary")))
        }
        for (status in listOf(400, 401, 403, 404)) {
            assertFalse(Api.retrySignIn(Api.HttpFailure(status, "rejected")))
        }
    }

    @Test
    fun reconnectionKeepsUncertainRequestsForRetryWithTheirOriginalIdentity() {
        for (status in listOf(401, 408, 429, 500, 503)) assertFalse(Outbox.rejected(status))
        val key = "stable-submission"
        val task = JSONObject().put("request_id", key).put("prompt", "send once")
        val body =
            JSONObject()
                .put("request_id", "local-delivery-key")
                .put("task", task)
                .put("images", JSONArray())
        val wire = Outbox.wireBody("/v1/tasks/submit", body)
        assertEquals(key, wire.getJSONObject("task").getString("request_id"))
        assertFalse(wire.has("request_id"))
        assertEquals("local-delivery-key", body.getString("request_id"))
        assertEquals(wire.toString(), Outbox.wireBody("/v1/tasks/submit", body).toString())
    }

    @Test
    fun updateChecksumValidationPreservesExactReleaseAssetName() {
        val hash = "a".repeat(64)
        val filename = "yoloforge-android-v1.2.3.apk"
        assertEquals(hash, Updates.checksum("$hash  $filename\n", filename))
        for (text in listOf("$hash other.apk", "${"a".repeat(63)} $filename", "$hash")) {
            assertThrows(Exception::class.java) { Updates.checksum(text, filename) }
        }
    }

    @Test
    fun submittedContentRetainsAttachmentsAndDoesNotMutatePersistedDraft() {
        val files = JSONArray().put(JSONObject().put("name", "note.txt").put("text", "complete"))
        val images = JSONArray().put(JSONObject().put("name", "image.png").put("data", "fixture"))
        val submission =
            JSONObject()
                .put("request_id", "nested")
                .put("files", files)
                .put("images", images)
                .put("task", JSONObject().put("request_id", "once"))
        val pending = JSONObject().put("request_id", "local").put("submission", submission)
        val wire = Outbox.wireBody("/v1/directs/chat/prompt", pending).getJSONObject("submission")
        assertSame(files, wire.getJSONArray("files"))
        assertSame(images, wire.getJSONArray("images"))
        assertFalse(wire.has("request_id"))
        assertFalse(wire.getBoolean("include_project_knowledge"))
        assertFalse(submission.has("include_project_knowledge"))
        assertEquals("nested", submission.getString("request_id"))
        assertEquals("local", pending.getString("request_id"))
    }
}
