package dev.yoloforge.mobile

import org.json.JSONObject

internal object ProjectRelease {
    fun duration(release: JSONObject?): String? {
        if (
            release == null ||
                release.optString("status") !in listOf("succeeded", "failed", "cancelled") ||
                release.isNull("finished_unix_ms") ||
                release.isNull("started_unix_ms")
        )
            return null
        val start = release.optLong("started_unix_ms", -1)
        val end = release.optLong("finished_unix_ms", -1)
        if (start < 0 || end < start) return null
        val seconds = (end - start) / 1000
        val value =
            when {
                seconds >= 3600 -> "${seconds / 3600} h ${seconds / 60 % 60} min ${seconds % 60} s"
                seconds >= 60 -> "${seconds / 60} min ${seconds % 60} s"
                else -> "$seconds s"
            }
        return "Dauer: $value"
    }

    fun busyReason(overview: JSONObject?) =
        if (hasRunningRelease(overview))
            "Ein anderer Release reserviert Tags und Veröffentlichung. Nach seinem Abschluss wird der Release-Start automatisch freigegeben."
        else "Das Projekt ist pausiert. Projekt fortsetzen, um ein Release zu starten."

    fun hasRunningRelease(overview: JSONObject?): Boolean {
        val history = overview?.optJSONArray("history") ?: return false
        return (0 until history.length()).any {
            IntentFlow.field(history.optJSONObject(it), "status") == "running"
        }
    }

    fun title(release: JSONObject?): String {
        val tag = IntentFlow.field(release, "tag")
        if (tag.trim { it <= ' ' }.isNotEmpty()) return tag
        val attributes = IntentFlow.child(release, "attributes")
        if (attributes != null)
            for (key in listOf("RESUME_TAG", "RELEASE_TAG", "TAG")) {
                val value = attributes.opt(key)
                if (value is String && value.trim { it <= ' ' }.isNotEmpty()) return value
            }
        return if (IntentFlow.field(release, "status") == "running")
            "Tag wird noch automatisch gesetzt …"
        else "Kein Tag gesetzt"
    }

    fun definition(runner: JSONObject?): JSONObject? {
        val config = IntentFlow.child(runner, "configuration")
        return if (IntentFlow.field(config, "state") == "ready")
            IntentFlow.child(config, "definition")
        else null
    }

    fun sameDefinition(pinned: JSONObject?, candidate: JSONObject?): Boolean =
        candidate != null &&
            IntentFlow.field(pinned, "script") == IntentFlow.field(candidate, "script") &&
            IntentFlow.field(pinned, "manifest_blob") ==
                IntentFlow.field(candidate, "manifest_blob")

    fun refreshedForm(previous: JSONObject?, next: JSONObject, values: JSONObject): JSONObject {
        val refreshed = JSONObject(next.toString())
        val fields =
            requireNotNull(IntentFlow.child(refreshed, "manifest")).optJSONArray("attributes")
        val oldFields =
            requireNotNull(IntentFlow.child(previous, "manifest")).optJSONArray("attributes")
        if (fields != null && oldFields != null)
            for (i in 0 until fields.length()) {
                val field = fields.getJSONObject(i)
                val key = field.optString("key")
                for (j in 0 until oldFields.length()) {
                    val old = oldFields.getJSONObject(j)
                    if (
                        key == old.optString("key") &&
                            field.optString("kind") == old.optString("kind") &&
                            values.has(key)
                    ) {
                        try {
                            field.put("default", value(field, values.opt(key)))
                        } catch (_: IllegalArgumentException) {}
                    }
                }
            }
        return refreshed
    }

    fun value(field: JSONObject, raw: Any?): Any {
        val kind = field.optString("kind")
        if (
            raw == null ||
                raw == JSONObject.NULL ||
                (raw is String && raw.trim { it <= ' ' }.isEmpty() && kind != "choice")
        ) {
            require(!field.optBoolean("required")) { "Pflichtfeld" }
            return JSONObject.NULL
        }
        when (kind) {
            "checkbox" -> if (raw is Boolean) return raw
            "text" ->
                if (
                    raw is String &&
                        raw.toByteArray(Charsets.UTF_8).size <= 4096 &&
                        '\u0000' !in raw
                )
                    return raw
            "number" ->
                try {
                    val text = raw.toString().trim { it <= ' ' }
                    if (text.matches(Regex("[+-]?\\d+"))) return text.toLong()
                    if (
                        text.matches(Regex("[+-]?(?:\\d+(?:\\.\\d*)?|\\.\\d+)(?:[eE][+-]?\\d+)?"))
                    ) {
                        val number = text.toDouble()
                        if (number.isFinite()) return number
                    }
                } catch (_: NumberFormatException) {}
            "choice" -> {
                val options = field.optJSONArray("options")
                if (options != null)
                    for (i in 0 until options.length()) if (options.optString(i) == raw) return raw
            }
        }
        throw IllegalArgumentException("Ungültiger Wert")
    }

    fun status(release: JSONObject?): String =
        when (IntentFlow.field(release, "status")) {
            "running" ->
                if (requireNotNull(release).optBoolean("cancel_requested")) "Wird abgebrochen …"
                else "Läuft"
            "succeeded" -> "Abgeschlossen"
            "failed" -> "Fehlgeschlagen"
            "cancelled" -> "Abgebrochen"
            else -> "Unbekannt"
        }
}
