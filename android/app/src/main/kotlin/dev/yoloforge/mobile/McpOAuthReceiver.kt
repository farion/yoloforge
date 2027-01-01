package dev.yoloforge.mobile

import fi.iki.elonen.NanoHTTPD
import kotlinx.coroutines.CompletableDeferred
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** RFC 8252 loopback callback, matching the existing Factory/Desktop redirect contract. */
internal class McpOAuthReceiver(port: Int = 52818) : AutoCloseable {
    val callback = CompletableDeferred<JsonObject>()
    @Volatile var attempt: String? = null
    private val server =
        object : NanoHTTPD("127.0.0.1", port) {
            override fun serve(session: IHTTPSession): Response {
                val state = session.parameters["state"]?.singleOrNull()
                val expected = attempt
                if (
                    session.method != Method.GET ||
                        session.uri != "/mcp-oauth/callback" ||
                        expected.isNullOrEmpty() ||
                        state != expected
                ) {
                    return newFixedLengthResponse(
                        Response.Status.BAD_REQUEST,
                        MIME_PLAINTEXT,
                        "Anmeldung nicht angenommen.",
                    )
                }
                val code = session.parameters["code"]?.singleOrNull()
                val failure = session.parameters["error"]?.singleOrNull()
                if (
                    (code == null) == (failure == null) ||
                        (code?.length ?: 0) > 4096 ||
                        (failure?.length ?: 0) > 1024
                ) {
                    return newFixedLengthResponse(
                        Response.Status.BAD_REQUEST,
                        MIME_PLAINTEXT,
                        "Ungültige Anmeldung.",
                    )
                }
                callback.complete(
                    JsonObject(
                        buildMap {
                            put("state", JsonPrimitive(state))
                            code?.let { put("code", JsonPrimitive(it)) }
                            failure?.let { put("error", JsonPrimitive(it)) }
                        }
                    )
                )
                return newFixedLengthResponse(
                    Response.Status.OK,
                    MIME_PLAINTEXT,
                    "Bitte zur YoloForge-App zurückkehren.",
                )
            }
        }

    fun start() = server.start(NanoHTTPD.SOCKET_READ_TIMEOUT, false)

    override fun close() {
        server.stop()
        callback.cancel()
    }
}
