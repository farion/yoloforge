package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

private fun equal(a: Any?, b: Any?): Boolean =
    if (a is Number && b is Number) a.toDouble().compareTo(b.toDouble()) == 0 else a == b

class FormCondition(val key: String, val op: String, val value: Any?) {
    init {
        require(op == "eq" || op == "neq") { "Unbekannte Formularbedingung" }
    }

    internal fun accepts(source: FormFieldUi?): Boolean {
        val matches =
            try {
                source != null && equal(source.typed(), value)
            } catch (_: IllegalArgumentException) {
                false
            }
        return matches == (op == "eq")
    }
}

class FormOptionUi(val value: Any?, label: String = value.toString(), description: String = "") {
    val label = if (description.isEmpty()) label else "$label — $description"
}

class FormFieldUi(
    val key: String,
    val type: String,
    initial: Any? = null,
    val title: String = key,
    val description: String = "",
    val required: Boolean = false,
    val hidden: Boolean = false,
    val conditions: List<FormCondition> = emptyList(),
    val options: List<FormOptionUi> = emptyList(),
    custom: Boolean = false,
    private val length: IntRange = 0..Int.MAX_VALUE,
    private val minimum: Double = -Double.MAX_VALUE,
    private val maximum: Double = Double.MAX_VALUE,
    minItems: Int? = null,
    maxItems: Int = Int.MAX_VALUE,
) {
    init {
        require(supportsType(type)) { "Feldtyp $type bitte in OpenCode beantworten" }
    }

    companion object {
        fun supportsType(type: String): Boolean =
            when (type) {
                "string",
                "integer",
                "number",
                "boolean",
                "multiselect" -> true
                else -> false
            }
    }

    val multiple = type == "multiselect"
    val numeric = type == "integer" || type == "number"
    private val items = (minItems ?: if (required) 1 else 0)..maxItems
    val picker = !multiple && type != "boolean" && options.isNotEmpty() && !custom
    val customValues = multiple && (custom || options.isEmpty())
    var text by mutableStateOf(initial?.toString().orEmpty())
    var checked by mutableStateOf(initial == true)
    var index by mutableStateOf(0)
        private set

    var selected by mutableStateOf(emptySet<Int>())
        private set

    init {
        if (picker) index = options.indexOfLast { equal(initial, it.value) }.coerceAtLeast(0)
        if (multiple) {
            val remaining = (initial as? List<*>).orEmpty().toMutableSet()
            selected =
                options.indices.filterTo(mutableSetOf()) { remaining.remove(options[it].value) }
            text = remaining.joinToString("\n")
        }
    }

    fun select(position: Int) {
        val option = options.getOrNull(position) ?: return
        when {
            picker -> index = position
            multiple ->
                selected = if (position in selected) selected - position else selected + position
            type != "boolean" -> text = option.value.toString()
        }
    }

    fun draft(): Any? =
        when {
            picker -> options[index].value
            type == "boolean" -> checked
            multiple ->
                buildSet {
                        for (i in options.indices) if (i in selected)
                            add(options[i].value.toString())
                        if (customValues)
                            text.split(Regex("\\r?\\n")).filterTo(this) { it.isNotEmpty() }
                    }
                    .toList()
            else -> text
        }

    internal fun typed(): Any? {
        if (picker || !numeric) return draft()
        if (text.isEmpty()) return null
        // JSON numbers use ASCII; JVM and Native accept different Unicode digits.
        val number =
            when {
                text.any { it.code > 127 } -> null
                type == "integer" -> text.toLongOrNull()
                else -> text.toDoubleOrNull()?.takeIf { it.isFinite() }
            }
        return requireNotNull(number) { "$title: gueltigen Wert eingeben" }
    }

    internal fun answer(): Any? {
        val value = typed()
        when {
            value == null || value == "" -> {
                require(!required) { "Pflichtfeld fehlt: $title" }
                return null
            }
            value is String ->
                require(TextPolicy.codePoints(value) in length) { "Textlaenge ungueltig: $key" }
            value is Number ->
                require(value.toDouble() in minimum..maximum) {
                    "Zahl ausserhalb des Bereichs: $key"
                }
            value is List<*> ->
                require(value.size in items) { "Anzahl der Auswahlwerte ungueltig: $key" }
        }
        return value
    }
}

class FormState(size: Int, read: (Int) -> FormFieldUi) {
    init {
        require(size <= 64) { "Zu viele Formularfelder" }
    }

    constructor(vararg fields: FormFieldUi) : this(fields.size, fields::get)

    val fields = List(size, read)
    private val byKey = fields.associateBy { it.key }

    init {
        require(byKey.size == fields.size) { "Doppelter Feldschluessel" }
    }

    private fun enabled(field: FormFieldUi): Boolean =
        field.conditions.all { it.accepts(byKey[it.key]) }

    fun visible(field: FormFieldUi): Boolean = !field.hidden && enabled(field)

    fun answer(): Map<String, Any> = buildMap {
        for (field in fields) if (enabled(field)) field.answer()?.let { put(field.key, it) }
    }
}
