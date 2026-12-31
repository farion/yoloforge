package dev.yoloforge.mobile

import org.json.JSONObject

/** One runtime envelope; values remain opaque JSON so cached history is never projected away. */
internal object VaultFormat {
    const val MARKER = "__yoloforge_format"
    const val VERSION = 1
    private const val FORMAT = "yoloforge-vault"

    fun marker(): String = JSONObject().put("format", FORMAT).put("version", VERSION).toString()

    fun validateMarker(raw: String) {
        val value = JSONObject(raw)
        require(value.opt("format") == FORMAT && value.opt("version") == VERSION) {
            "Unsupported local vault format/version: $raw; storage unchanged"
        }
        require(value.keys().asSequence().toSet() == setOf("format", "version")) {
            "Unsupported local vault marker fields; storage unchanged"
        }
    }

    fun envelope(iv: String, data: String): JSONObject =
        JSONObject().put("format", FORMAT).put("version", VERSION).put("iv", iv).put("data", data)

    fun validateEnvelope(name: String, value: JSONObject) {
        require(value.opt("format") == FORMAT && value.opt("version") == VERSION) {
            "$name: unsupported local vault ${value.opt("format")}/${value.opt("version")}; " +
                "supported $FORMAT/$VERSION; storage unchanged"
        }
        require(
            value.keys().asSequence().toSet() == setOf("format", "version", "iv", "data") &&
                value.opt("iv") is String &&
                value.opt("data") is String
        ) {
            "$name: unsupported local vault envelope fields; storage unchanged"
        }
    }

    fun validateCurrent(records: Map<String, String>, validated: Map<String, String> = emptyMap()) {
        validateMarker(
            requireNotNull(records[MARKER]) {
                "Local vault format marker missing; storage unchanged"
            }
        )
        records.forEach { (name, raw) ->
            if (name != MARKER && validated[name] != raw) validateEnvelope(name, JSONObject(raw))
        }
    }
}
