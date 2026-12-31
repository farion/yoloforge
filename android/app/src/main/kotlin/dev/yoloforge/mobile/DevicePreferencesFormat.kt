package dev.yoloforge.mobile

import org.json.JSONObject

/** Native Activity preferences retain their values and gain an explicit schema fence. */
internal object DevicePreferencesFormat {
    const val MARKER = "__yoloforge_format"
    const val FORMAT = "yoloforge-device-settings"
    const val VERSION = 1

    fun marker(): String = JSONObject().put("format", FORMAT).put("version", VERSION).toString()

    fun validate(records: Map<String, *>) {
        val raw = records[MARKER]
        require(raw is String) { "Device settings format marker missing; preferences unchanged" }
        val marker = JSONObject(raw)
        require(
            marker.keys().asSequence().toSet() == setOf("format", "version") &&
                marker.opt("format") == FORMAT &&
                marker.opt("version") == VERSION
        ) {
            "Unsupported device settings format/version: $raw; preferences unchanged"
        }
        validateValues(records - MARKER)
    }

    fun validateValues(records: Map<String, *>) {
        records.forEach { (name, value) ->
            when {
                name == "navigation" -> {
                    require(value is String) {
                        "$name: expected navigation JSON; preferences unchanged"
                    }
                    NavigationSnapshot.fromLegacyJson(JSONObject(value))
                }
                name == "intent-submit-mode" ->
                    require(value is String && IntentSubmitMode.entries.any { it.name == value }) {
                        "$name: unsupported saved mode $value; preferences unchanged"
                    }
                name.startsWith("direct-action/") ->
                    require(value is Boolean) {
                        "$name: expected a saved confirmation boolean; preferences unchanged"
                    }
                else ->
                    throw IllegalArgumentException(
                        "$name: unsupported device setting; preferences unchanged"
                    )
            }
        }
    }
}
