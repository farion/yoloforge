package dev.yoloforge.mobile

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.setValue

data class ReleaseRunner(val id: String, val name: String)

enum class ReleaseKind {
    TEXT,
    NUMBER,
    CHECKBOX,
    CHOICE,
    UNKNOWN,
}

data class ReleaseField(
    val key: String,
    val kind: ReleaseKind,
    val label: String = key,
    val required: Boolean = false,
    val options: List<String> = emptyList(),
    val defaultText: String? = null,
    val defaultChecked: Boolean? = null,
) {
    val binary
        get() = required || defaultChecked != null

    fun validate(raw: Any?): Any? {
        if (
            raw == null ||
                (raw is String && raw.trim { it <= ' ' }.isEmpty() && kind != ReleaseKind.CHOICE)
        ) {
            require(!required) { "Pflichtfeld" }
            return null
        }
        when (kind) {
            ReleaseKind.CHECKBOX -> if (raw is Boolean) return raw
            ReleaseKind.TEXT ->
                if (raw is String && raw.encodeToByteArray().size <= 4096 && '\u0000' !in raw)
                    return raw
            ReleaseKind.NUMBER -> {
                val text = raw.toString().trim { it <= ' ' }
                val number =
                    when {
                        integer.matches(text) -> text.toLongOrNull()
                        decimal.matches(text) -> text.toDoubleOrNull()?.takeIf { it.isFinite() }
                        else -> null
                    }
                if (number != null) return number
            }
            ReleaseKind.CHOICE -> if (raw is String && raw in options) return raw
            ReleaseKind.UNKNOWN -> Unit
        }
        throw IllegalArgumentException("Ungültiger Wert")
    }

    private companion object {
        val integer = Regex("[+-]?\\d+")
        val decimal = Regex("[+-]?(?:\\d+(?:\\.\\d*)?|\\.\\d+)(?:[eE][+-]?\\d+)?")
    }
}

/** Canonical ephemeral inputs; validation never drops a previously entered value. */
class ReleaseFormState(
    val attributes: List<ReleaseField>,
    val runners: List<ReleaseRunner>,
    val runnerSelection: Boolean,
    preferredRunner: String?,
) {
    val text =
        attributes
            .filter { it.kind != ReleaseKind.CHECKBOX && it.kind != ReleaseKind.CHOICE }
            .associate { it.key to TextFieldState(it.defaultText.orEmpty()) }
    val checks = mutableStateMapOf<String, Boolean?>()
    val choices = mutableStateMapOf<String, String?>()
    val errors = mutableStateMapOf<String, String>()
    var runnerIndex by
        mutableIntStateOf(runners.indexOfFirst { it.id == preferredRunner }.coerceAtLeast(0))

    init {
        for (field in attributes) {
            when (field.kind) {
                ReleaseKind.CHECKBOX ->
                    checks[field.key] = if (field.binary) field.defaultChecked == true else null
                ReleaseKind.CHOICE ->
                    choices[field.key] = field.defaultText?.takeIf { it in field.options }
                else -> Unit
            }
        }
    }

    private val initialText = text.mapValues { it.value.text.toString() }
    private val initialChecks = checks.toMap()
    private val initialChoices = choices.toMap()
    private val initialRunner = runnerId()

    fun hasChanges(): Boolean =
        text.any { (key, value) -> value.text.toString() != initialText[key] } ||
            checks.toMap() != initialChecks ||
            choices.toMap() != initialChoices ||
            runnerId() != initialRunner

    fun runnerId(): String? = if (runnerSelection) runners.getOrNull(runnerIndex)?.id else null

    fun validatedValues(): Map<String, Any?>? {
        errors.clear()
        val result = mutableMapOf<String, Any?>()
        for (field in attributes) {
            val key = field.key
            val value = text[key]?.text?.toString() ?: choices[key] ?: checks[key]
            try {
                result[key] = field.validate(value)
            } catch (invalid: IllegalArgumentException) {
                errors[key] = invalid.message ?: "Ungültige Eingabe"
            }
        }
        return if (errors.isEmpty()) result else null
    }
}
