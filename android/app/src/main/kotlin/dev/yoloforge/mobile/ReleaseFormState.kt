package dev.yoloforge.mobile

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONObject

/** Canonical ephemeral inputs; validation never drops a previously entered value. */
internal class ReleaseFormState(
    val attributes: List<JSONObject>,
    val runners: List<JSONObject>,
    val runnerSelection: Boolean,
    preferredRunner: String?,
) {
    val text =
        attributes
            .filter { it.optString("kind") !in listOf("checkbox", "choice") }
            .associate { it.optString("key") to TextFieldState(IntentFlow.field(it, "default")) }
    val choices = mutableStateMapOf<String, Any>()
    val errors = mutableStateMapOf<String, String>()
    var runnerIndex by
        mutableStateOf(
            runners.indexOfFirst { it.optString("id") == preferredRunner }.coerceAtLeast(0)
        )

    init {
        for (field in attributes) {
            val initial = field.opt("default")
            choices[field.optString("key")] =
                when (field.optString("kind")) {
                    "checkbox" ->
                        if (field.optBoolean("required") || initial is Boolean) initial == true
                        else JSONObject.NULL
                    "choice" -> if (options(field).contains(initial)) initial!! else JSONObject.NULL
                    else -> JSONObject.NULL
                }
        }
    }

    private val initialText = text.mapValues { it.value.text.toString() }
    private val initialChoices = choices.toMap()
    private val initialRunner = runnerId()

    fun hasChanges(): Boolean =
        text.any { (key, value) -> value.text.toString() != initialText[key] } ||
            choices.toMap() != initialChoices ||
            runnerId() != initialRunner

    fun runnerId(): String? =
        if (runnerSelection) runners.getOrNull(runnerIndex)?.optString("id") else null

    fun values(): JSONObject? {
        errors.clear()
        val result = JSONObject()
        for (field in attributes) {
            val key = field.optString("key")
            val value = text[key]?.text?.toString() ?: choices[key] ?: JSONObject.NULL
            try {
                result.put(key, ProjectRelease.value(field, value))
            } catch (invalid: IllegalArgumentException) {
                errors[key] = invalid.message ?: "Ungültige Eingabe"
            }
        }
        return if (errors.isEmpty()) result else null
    }

    companion object {
        fun options(field: JSONObject): List<String> {
            val array = field.optJSONArray("options") ?: return emptyList()
            return (0 until array.length()).map { array.optString(it) }
        }
    }
}
