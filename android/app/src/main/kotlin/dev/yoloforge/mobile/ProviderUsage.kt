package dev.yoloforge.mobile

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject

/** Only provider-reported quotas. Never estimate from local token counters. */
internal object ProviderUsage {
    const val ORANGE = 0xfff49136.toInt()

    fun barColor(remaining: Double?, timeRemaining: Double?): Int {
        if (remaining == null) return FactoryStyle.MUTED
        if (timeRemaining != null) {
            val deficit = timeRemaining * 100 - remaining
            return when {
                deficit > 40 -> FactoryStyle.RED
                deficit > 0 -> ORANGE
                else -> FactoryStyle.GREEN
            }
        }
        return when {
            remaining <= 5 -> FactoryStyle.RED
            remaining <= 20 -> FactoryStyle.AMBER
            else -> FactoryStyle.GREEN
        }
    }

    fun interface Reader {
        fun read(path: String): Any?
    }

    data class Read(val rows: JSONArray?, val error: String?) {
        fun rowsOr(previous: JSONArray) = rows ?: previous
    }

    fun read(reader: Reader): Read {
        return try {
            val rows = reader.read("/v1/models/usage")
            require(rows is JSONArray) { "quota response" }
            Read(rows, null)
        } catch (failure: Exception) {
            Read(
                null,
                "Kontingente konnten nicht geladen werden: ${failure.message ?: failure.javaClass.simpleName}",
            )
        }
    }

    fun remaining(row: JSONObject, now: Long, online: Boolean): Double? {
        if (!online || (!row.isNull("issue") && row.optString("issue") != "request_failed"))
            return null
        var remaining: Double? = null
        val windows = row.optJSONArray("windows") ?: return null
        for (i in 0 until windows.length()) {
            val window = windows.optJSONObject(i) ?: continue
            if (!window.isNull("scope") && row.optString("provider_id") != "google") continue
            if (!window.isNull("resets_unix_ms") && window.optLong("resets_unix_ms") <= now)
                return null
            val reported = window.optDouble("remaining_percent", Double.NaN)
            if (!reported.isFinite()) continue
            val value = reported.coerceIn(0.0, 100.0)
            remaining = remaining?.let { minOf(it, value) } ?: value
        }
        return remaining
    }

    private fun bindingWindow(row: JSONObject, now: Long, online: Boolean): JSONObject? {
        val remaining = remaining(row, now, online) ?: return null
        val windows = row.optJSONArray("windows") ?: return null
        for (i in 0 until windows.length()) {
            val window = windows.optJSONObject(i) ?: continue
            if (!window.isNull("scope") && row.optString("provider_id") != "google") continue
            val value = window.optDouble("remaining_percent", Double.NaN)
            if (!value.isFinite() || value.coerceIn(0.0, 100.0) != remaining) continue
            return window
        }
        return null
    }

    fun remainingTimeFraction(row: JSONObject, now: Long, online: Boolean): Double? {
        val window = bindingWindow(row, now, online) ?: return null
        if (window.isNull("resets_unix_ms")) return null
        val seconds = window.optDouble("duration_seconds", 0.0)
        if (!seconds.isFinite() || seconds <= 0) return null
        return ((window.optLong("resets_unix_ms") - now) / (seconds * 1000)).coerceIn(0.0, 1.0)
    }

    fun resetCountdown(row: JSONObject, now: Long, online: Boolean): String? {
        val window = bindingWindow(row, now, online) ?: return null
        if (window.isNull("resets_unix_ms")) return null
        val minutes = (window.optLong("resets_unix_ms") - now) / 60000
        return when {
            minutes >= 1440 -> "${minutes / 1440}d ${minutes / 60 % 24}h"
            minutes >= 60 -> "${minutes / 60}h ${minutes % 60}m"
            minutes > 0 -> "${minutes}m"
            else -> "<1m"
        }
    }

    fun time(millis: Long): String =
        SimpleDateFormat("dd.MM. HH:mm", Locale.getDefault()).format(Date(millis))

    fun providerLabel(row: JSONObject): String? {
        val id = row.optString("access_id")
        if (id == "claude-agent") return "Claude Agent (OpenCode)"
        if (id == "opencode") return "OpenCode (kostenlos)"
        if (reservedAccess(id, "factory-github-copilot-")) return "GitHub Copilot"
        for ((key, name) in
            listOf(
                "google" to "Google Gemini",
                "openrouter" to "OpenRouter",
                "anthropic" to "Anthropic (Claude)",
                "litellm" to "LiteLLM",
                "ollama" to "Ollama",
                "opencode-console" to "OpenCode Console",
            )) if (reservedAccess(id, "factory-$key-")) return name
        return if (row.optString("provider_id") == "openai" || id.startsWith("factory-openai-"))
            "OpenAI (ChatGPT)"
        else null
    }

    private fun reservedAccess(id: String, prefix: String): Boolean {
        if (!id.startsWith(prefix)) return false
        val suffix = id.substring(prefix.length)
        return try {
            UUID.fromString(suffix).toString() == suffix
        } catch (_: IllegalArgumentException) {
            false
        }
    }

    fun rowLabel(row: JSONObject): String {
        val name = row.optString("name")
        val provider = providerLabel(row) ?: return name
        val normalized = provider.lowercase(Locale.ROOT)
        val accessName = name.lowercase(Locale.ROOT)
        if (
            accessName.contains(normalized) ||
                normalized.substringBefore(" (") == accessName.trim { it <= ' ' }
        )
            return name
        return "$name  $provider"
    }

    fun details(row: JSONObject, online: Boolean, now: Long) = tooltip(row, online, now).plainText()

    fun tooltip(row: JSONObject, online: Boolean, now: Long): InfoTooltip {
        val text = StringBuilder(providerLabel(row) ?: row.optString("provider_id"))
        if (!row.isNull("plan")) text.append("\nAbo: ").append(row.optString("plan"))
        if (row.optString("provider_id") == "google")
            text.append(
                "\nGoogle-Cloud-Messstand, verzögert. Der Balken zeigt das knappste gemeldete Modellkontingent, kein gemeinsames Guthaben."
            )
        if (!online) text.append("\nKeine Verbindung zur Factory.")
        var info = InfoTooltip(row.optString("name"), text.toString())
        text.setLength(0)
        val windows = row.optJSONArray("windows")
        if (windows != null)
            for (i in 0 until windows.length()) {
                val window = windows.optJSONObject(i) ?: continue
                val seconds = window.optDouble("duration_seconds")
                if (text.isNotEmpty()) text.append('\n')
                if (!window.isNull("scope")) text.append(window.optString("scope")).append(": ")
                text.append(
                    String.format(
                        Locale.getDefault(),
                        "%.1f %s: %.0f %% verbleibend",
                        seconds /
                            (if (seconds >= 86400) 86400 else if (seconds < 3600) 60 else 3600),
                        if (seconds >= 86400) "Tage"
                        else if (seconds < 3600) "Minuten" else "Stunden",
                        window.optDouble("remaining_percent"),
                    )
                )
                if (!window.isNull("resets_unix_ms"))
                    text.append("\nZurücksetzung: ").append(time(window.optLong("resets_unix_ms")))
            }
        info = info.section("Kontingent", text.toString())
        text.setLength(0)
        when (row.optString("issue", "")) {
            "not_reported" -> text.append("\nDieser Provider meldet kein Restkontingent.")
            "authentication_required" ->
                text.append(
                    if (row.optString("provider_id") == "google")
                        "\nGoogle-Cloud-Zugriff abgelehnt. Prüfe den Service-Account-Schlüssel, die Rolle „Monitoring Viewer“ und die aktivierte Cloud Monitoring API."
                    else "\nKontingentabfrage erfordert eine gültige Anmeldung."
                )
            "request_failed" ->
                text.append("\nKontingentabfrage fehlgeschlagen. Wird automatisch erneut versucht.")
            "cloud_configuration_required" ->
                text.append(
                    "\nOptional: In den Factory-Settings am Gemini-Zugang die Google-Cloud-Kontingentanzeige einrichten."
                )
            "cloud_metrics_unavailable" ->
                text.append(
                    "\nGoogle Cloud liefert für dieses Projekt derzeit keine passenden Gemini-Kontingentmesswerte. Verbrauch und Limits sind in Google AI Studio verfügbar."
                )
            "cloud_permission_denied" ->
                text.append(
                    "\nGoogle Cloud verweigert den Lesezugriff (HTTP 403). Prüfe die technische Projekt-ID und die Rolle „Monitoring Viewer“ des Service Accounts im Zielprojekt."
                )
            "cloud_api_disabled" ->
                text.append(
                    "\nDie Cloud Monitoring API ist für die Abfrage nicht aktiviert. Aktiviere sie im Zielprojekt und gegebenenfalls im Projekt des Service Accounts."
                )
            "cloud_resource_not_found" ->
                text.append(
                    "\nGoogle Cloud findet das angefragte Projekt oder die Metrik nicht (HTTP 404). Verwende die technische Projekt-ID, nicht den Anzeigenamen."
                )
            "cloud_invalid_request" ->
                text.append(
                    "\nGoogle Cloud hat die Monitoring-Abfrage abgelehnt (HTTP 400). Prüfe zuerst die technische Projekt-ID. Bei korrekter ID muss die Factory-Abfrage korrigiert werden."
                )
            "cloud_billing_required" ->
                text.append(
                    "\nGoogle verlangt für das Lesen der Monitoring-Messwerte ein aktiviertes Abrechnungskonto. Das kann auch die Gemini-Nutzung dieses Projekts kostenpflichtig machen. Ohne Abrechnung die Kontingente in Google AI Studio ansehen."
                )
            else ->
                if (online && remaining(row, now, true) == null)
                    text.append("\nKontingent wird aktualisiert.")
        }
        if (!row.isNull("checked_unix_ms"))
            text.append("\nAktualisiert: ").append(time(row.optLong("checked_unix_ms")))
        return info.section("Status", text.toString().dropWhile { Character.isWhitespace(it) })
    }
}
