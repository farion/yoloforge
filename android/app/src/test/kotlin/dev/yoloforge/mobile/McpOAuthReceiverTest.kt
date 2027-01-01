package dev.yoloforge.mobile

import java.net.HttpURLConnection
import java.net.ServerSocket
import java.net.URI
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.Test

class McpOAuthReceiverTest {
    @Test
    fun onlyMatchingStateAndExactlyOneCallbackResultAreAccepted() = runBlocking {
        val port = ServerSocket(0).use { it.localPort }
        McpOAuthReceiver(port).use { receiver ->
            receiver.attempt = "active"
            receiver.start()
            val base = "http://127.0.0.1:$port"
            assertEquals(400, request("$base/mcp-oauth/callback?state=other&code=private"))
            assertEquals(400, request("$base/other?state=active&code=private"))
            assertEquals(400, request("$base/mcp-oauth/callback?state=active&code=one&code=two"))
            assertEquals(
                400,
                request("$base/mcp-oauth/callback?state=active&code=one&error=denied"),
            )
            assertFalse(receiver.callback.isCompleted)
            assertEquals(200, request("$base/mcp-oauth/callback?state=active&code=accepted"))
            val result = withTimeout(1_000) { receiver.callback.await() }
            assertEquals("active", result.settingsText("state"))
            assertEquals("accepted", result.settingsText("code"))
        }
    }

    @Test
    fun closingListenerCancelsPendingCallbackAndReleasesPort() {
        val port = ServerSocket(0).use { it.localPort }
        val receiver = McpOAuthReceiver(port)
        receiver.start()
        receiver.close()
        assertTrue(receiver.callback.isCancelled)
        McpOAuthReceiver(port).use { it.start() }
    }

    private fun request(url: String): Int {
        val connection = URI(url).toURL().openConnection() as HttpURLConnection
        connection.connectTimeout = 1_000
        connection.readTimeout = 1_000
        return try {
            connection.responseCode
        } finally {
            connection.disconnect()
        }
    }
}
