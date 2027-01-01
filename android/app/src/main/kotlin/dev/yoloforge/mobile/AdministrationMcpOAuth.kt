package dev.yoloforge.mobile

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

internal suspend fun AdministrationViewModel.awaitLocalProbe(initial: JsonObject): JsonObject {
    var status = initial
    return withTimeout(120_000) {
        while (status.settingsText("status") == "pending") {
            delay(1_000)
            status =
                exchange("GET", "/v1/mcp/local-tests/${status.settingsText("id")}") as JsonObject
        }
        status
    }
}

internal fun AdministrationViewModel.beginMcpOAuth(openUrl: (String) -> Unit) {
    val editor = editor
    val id = editor.key ?: return
    mcpVerifiedDraft = null
    editor.submit(
        action = { input ->
            val loopback =
                input.settingsText("redirect_uri") == "http://127.0.0.1:52818/mcp-oauth/callback"
            val receiver = if (loopback) McpOAuthReceiver() else null
            try {
                withContext(Dispatchers.IO) { receiver?.start() }
                val prompt =
                    exchange("POST", "/v1/mcp/remote/$id/oauth/prepare", remoteMcpPayload(input))
                        as JsonObject
                val attempt = prompt.settingsText("attempt")
                require(attempt.length == 43) {
                    "Die Factory hat keinen gültigen Anmeldeversuch geliefert."
                }
                mcpAttempt = attempt
                receiver?.attempt = attempt
                openUrl(prompt.settingsText("url"))
                withTimeout(600_000) {
                    if (receiver != null) {
                        val callback = receiver.callback.await()
                        exchange("POST", "/v1/mcp/remote/$id/oauth/complete", callback)
                    }
                    var status: JsonObject
                    do {
                        delay(2_000)
                        status =
                            exchange(
                                "POST",
                                "/v1/mcp/remote/$id/oauth/status",
                                buildJsonObject { put("attempt", attempt) },
                            )
                                as JsonObject
                    } while (status.settingsText("status") == "pending")
                    require(status.settingsText("status") == "verified") {
                        "OAuth-Anmeldung fehlgeschlagen. Bitte erneut anmelden."
                    }
                    mcpVerifiedDraft =
                        JsonObject(remoteMcpPayload(input).filterKeys { it != "name" })
                    status
                }
            } finally {
                withContext(NonCancellable + Dispatchers.IO) { receiver?.close() }
            }
        },
        success = {},
    )
}
