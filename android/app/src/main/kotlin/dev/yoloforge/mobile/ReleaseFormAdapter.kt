package dev.yoloforge.mobile

import org.json.JSONObject

internal fun JSONObject.releaseOptions(): List<String> {
    val array = optJSONArray("options") ?: return emptyList()
    return (0 until array.length()).map { array.optString(it) }
}

internal fun JSONObject.releaseField(): ReleaseField {
    val key = optString("key")
    val kind =
        when (optString("kind")) {
            "text" -> ReleaseKind.TEXT
            "number" -> ReleaseKind.NUMBER
            "checkbox" -> ReleaseKind.CHECKBOX
            "choice" -> ReleaseKind.CHOICE
            else -> ReleaseKind.UNKNOWN
        }
    return ReleaseField(
        key,
        kind,
        optString("label", key),
        optBoolean("required"),
        releaseOptions(),
        defaultText =
            if (kind == ReleaseKind.CHOICE) opt("default") as? String
            else IntentFlow.field(this, "default"),
        defaultChecked = opt("default") as? Boolean,
    )
}

internal fun releaseForm(
    attributes: List<JSONObject>,
    runners: List<JSONObject>,
    runnerSelection: Boolean,
    preferredRunner: String?,
) =
    ReleaseFormState(
        attributes.map { it.releaseField() },
        runners.map { ReleaseRunner(it.optString("id"), it.optString("name")) },
        runnerSelection,
        preferredRunner,
    )

internal fun ReleaseFormState.values(): JSONObject? =
    validatedValues()?.let { values ->
        JSONObject().apply { for ((key, value) in values) put(key, value ?: JSONObject.NULL) }
    }
