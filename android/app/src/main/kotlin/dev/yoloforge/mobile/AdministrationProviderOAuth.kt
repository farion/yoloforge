package dev.yoloforge.mobile

import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Reconcile the existing server receipt, rather than issuing another OAuth completion blindly. */
internal suspend fun AdministrationViewModel.completeProvider(
    access: String,
    attempt: String,
    code: JsonElement = JsonNull,
): JsonElement {
    val path = providerOAuthPath(access)
    val immediate =
        try {
            exchange(
                "POST",
                "$path/complete",
                buildJsonObject {
                    put("attempt_id", attempt)
                    put("code", code)
                },
            )
        } catch (failure: Exception) {
            if (failure is kotlinx.coroutines.CancellationException) throw failure
            if (failure is Api.HttpFailure && failure.status in 400..499) throw failure
            // The server continues completion independently of this HTTP connection.
            null
        }
    if (immediate != null) return providerCompletion(immediate as JsonObject)
    return withTimeout(600_000) {
        var result: JsonObject? = null
        while (result == null) {
            delay(1_000)
            val receipt =
                try {
                    exchange("GET", "$path/complete/$attempt") as JsonObject
                } catch (failure: Exception) {
                    if (failure is kotlinx.coroutines.CancellationException) throw failure
                    if (failure is Api.HttpFailure && failure.status in 400..499) throw failure
                    continue
                }
            val outcome = receipt.settingsObject("outcome")
            require(
                receipt.settingsText("attempt_id") == attempt &&
                    receipt.settingsText("access_id") == access
            ) {
                "Die Factory hat eine Bestätigung für eine andere Anmeldung geliefert."
            }
            when (outcome.settingsText("state")) {
                "completing" -> continue
                "not_started" ->
                    error(
                        "Die Factory hat den Abschluss noch nicht angenommen. Anmeldung erneut abschließen."
                    )
                "interrupted" ->
                    error("Die Factory hat die Anmeldung unterbrochen. Bitte neu anmelden.")
                "expired" -> error("Die Anmeldung ist abgelaufen. Bitte neu anmelden.")
                else -> result = providerCompletion(outcome)
            }
        }
        result
    }
}

private fun providerCompletion(outcome: JsonObject): JsonObject {
    if (outcome.settingsBoolean("connected")) return outcome
    error(
        when {
            outcome.settingsBoolean("cancelled") ->
                "Die Anmeldung wurde abgebrochen. Bitte neu anmelden."
            outcome.settingsText("state") == "wrong_account" ->
                "Die Anmeldung verwendet ein anderes Konto. Bitte mit dem zugehörigen Konto neu anmelden."
            outcome.settingsText("state") == "not_imported" ->
                "Die Factory konnte den Zugang nicht übernehmen. Bitte neu anmelden."
            outcome.settingsText("state") == "provider_unresolved" ->
                "Der Provider hat noch keinen nutzbaren Zugang geliefert. Bitte neu anmelden."
            else -> "Die Factory hat die Anmeldung nicht abgeschlossen. Bitte neu anmelden."
        }
    )
}
