package dev.yoloforge.mobile

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject

internal data class FormOptionUi(val label: String, val selected: Boolean)

internal data class FormFieldUi(
    val key: String,
    val title: String,
    val description: String,
    val required: Boolean,
    val visible: Boolean,
    val type: String,
    val mode: Mode,
    val text: String,
    val checked: Boolean,
    val options: List<FormOptionUi>,
    val custom: Boolean,
) {
    enum class Mode {
        TEXT,
        BOOLEAN,
        MULTISELECT,
        PICKER,
    }
}

/** Schema semantics are independent of widgets; drafts retain the original wire types. */
internal class FormModel(schemas: JSONArray, draft: JSONObject?) {
    private val fields = LinkedHashMap<String, Field>()
    private val mutableState = MutableStateFlow<List<FormFieldUi>>(emptyList())
    val state = mutableState.asStateFlow()

    private class Field(val schema: JSONObject, initial: Any?) {
        val key: String = schema.getString("key")
        val type: String = schema.getString("type")
        val options: List<JSONObject> = IntentFlow.records(schema.optJSONArray("options"))
        val mode: FormFieldUi.Mode =
            when {
                type == "boolean" -> FormFieldUi.Mode.BOOLEAN
                type == "multiselect" -> FormFieldUi.Mode.MULTISELECT
                options.isNotEmpty() && !schema.optBoolean("custom") -> FormFieldUi.Mode.PICKER
                else -> FormFieldUi.Mode.TEXT
            }
        val custom = type == "multiselect" && (schema.optBoolean("custom") || options.isEmpty())
        var text = if (initial == null || initial === JSONObject.NULL) "" else initial.toString()
        var checked = initial == true
        var selected = 0
        val checks = BooleanArray(options.size)

        init {
            if (mode == FormFieldUi.Mode.PICKER) {
                for ((index, option) in options.withIndex()) if (
                    equal(initial, option.opt("value"))
                )
                    selected = index
            }
            if (type == "multiselect") {
                val values = HashSet<String>()
                if (initial is JSONArray)
                    for (i in 0 until initial.length()) values.add(initial.getString(i))
                for ((index, option) in options.withIndex()) checks[index] =
                    values.remove(option.getString("value"))
                text = values.joinToString("\n")
            }
        }

        fun value(typed: Boolean): Any {
            if (mode == FormFieldUi.Mode.PICKER)
                return options.getOrNull(selected)?.get("value") ?: JSONObject.NULL
            if (mode == FormFieldUi.Mode.BOOLEAN) return checked
            if (type == "multiselect") {
                val values = JSONArray()
                val seen = HashSet<String>()
                for ((index, option) in options.withIndex()) if (checks[index]) {
                    val value = option.getString("value")
                    if (seen.add(value)) values.put(value)
                }
                if (custom)
                    for (value in text.split(Regex("\\r?\\n"))) if (
                        value.isNotEmpty() && seen.add(value)
                    )
                        values.put(value)
                return values
            }
            if (!typed || type == "string") return text
            if (text.isEmpty()) return JSONObject.NULL
            if (type == "integer") return java.lang.Long.valueOf(text)
            val number = java.lang.Double.parseDouble(text)
            require(number.isFinite()) { "Endliche Zahl eingeben" }
            return number
        }
    }

    init {
        require(schemas.length() <= 64) { "Zu viele Formularfelder" }
        for (i in 0 until schemas.length()) {
            val schema = schemas.getJSONObject(i)
            val key = schema.getString("key")
            val type = schema.getString("type")
            require(key !in fields) { "Doppelter Feldschluessel" }
            require(type in setOf("string", "integer", "number", "boolean", "multiselect")) {
                "Feldtyp $type bitte in OpenCode beantworten"
            }
            val conditions = schema.optJSONArray("when")
            if (conditions != null)
                for (j in 0 until conditions.length()) {
                    require(conditions.getJSONObject(j).optString("op") in setOf("eq", "neq")) {
                        "Unbekannte Formularbedingung"
                    }
                }
            // Validate every option instead of silently omitting malformed array entries.
            val options = schema.optJSONArray("options")
            if (options != null) for (j in 0 until options.length()) options.getJSONObject(j)
            val initial =
                if (draft != null && draft.has(key)) draft.opt(key) else schema.opt("default")
            fields[key] = Field(schema, initial)
        }
        project()
    }

    fun text(key: String, value: String) {
        val field = fields[key] ?: return
        field.text = value
        project()
    }

    fun check(key: String, value: Boolean) {
        val field = fields[key] ?: return
        field.checked = value
        project()
    }

    fun select(key: String, index: Int) {
        val field = fields[key] ?: return
        if (index !in field.options.indices) return
        when (field.mode) {
            FormFieldUi.Mode.PICKER -> field.selected = index
            FormFieldUi.Mode.MULTISELECT -> field.checks[index] = !field.checks[index]
            FormFieldUi.Mode.TEXT -> field.text = field.options[index].get("value").toString()
            FormFieldUi.Mode.BOOLEAN -> return
        }
        project()
    }

    fun draft(): JSONObject =
        JSONObject().also { values ->
            for ((key, field) in fields) values.put(key, field.value(false))
        }

    fun answer(): JSONObject {
        val values = JSONObject()
        for ((key, field) in fields) {
            if (!enabled(field)) continue
            val schema = field.schema
            val value =
                try {
                    field.value(true)
                } catch (_: Exception) {
                    throw Exception(schema.optString("title", key) + ": gueltigen Wert eingeben")
                }
            if (value === JSONObject.NULL || value is String && value.isEmpty()) {
                if (schema.optBoolean("required"))
                    throw Exception("Pflichtfeld fehlt: " + schema.optString("title", key))
                continue
            }
            if (value is String) {
                val length = value.codePointCount(0, value.length)
                if (
                    length < schema.optInt("minLength", 0) ||
                        length > schema.optInt("maxLength", Int.MAX_VALUE)
                )
                    throw Exception("Textlaenge ungueltig: $key")
            }
            if (value is Number) {
                val number = value.toDouble()
                if (
                    number < schema.optDouble("minimum", -Double.MAX_VALUE) ||
                        number > schema.optDouble("maximum", Double.MAX_VALUE)
                )
                    throw Exception("Zahl ausserhalb des Bereichs: $key")
            }
            if (value is JSONArray) {
                val minimum = schema.optInt("minItems", if (schema.optBoolean("required")) 1 else 0)
                if (
                    value.length() < minimum ||
                        value.length() > schema.optInt("maxItems", Int.MAX_VALUE)
                )
                    throw Exception("Anzahl der Auswahlwerte ungueltig: $key")
            }
            values.put(key, value)
        }
        return values
    }

    private fun enabled(field: Field): Boolean {
        val conditions = field.schema.optJSONArray("when") ?: return true
        for (i in 0 until conditions.length()) {
            val condition = conditions.optJSONObject(i) ?: return false
            val source = fields[condition.optString("key")]
            val value =
                try {
                    source?.value(true)
                } catch (_: Exception) {
                    null
                }
            val matches = equal(value, condition.opt("value"))
            if (if (condition.optString("op") == "eq") !matches else matches) return false
        }
        return true
    }

    private fun project() {
        mutableState.value =
            fields.values.map { field ->
                FormFieldUi(
                    field.key,
                    field.schema.optString("title", field.key),
                    field.schema.optString("description"),
                    field.schema.optBoolean("required"),
                    enabled(field) && !field.schema.optBoolean("hidden"),
                    field.type,
                    field.mode,
                    field.text,
                    field.checked,
                    field.options.mapIndexed { index, option ->
                        val label = option.optString("label", option.optString("value"))
                        val description = option.optString("description")
                        FormOptionUi(
                            if (description.isEmpty()) label else "$label — $description",
                            if (field.mode == FormFieldUi.Mode.MULTISELECT) field.checks[index]
                            else field.selected == index,
                        )
                    },
                    field.custom,
                )
            }
    }

    companion object {
        private fun equal(a: Any?, b: Any?): Boolean =
            if (a is Number && b is Number)
                java.lang.Double.compare(a.toDouble(), b.toDouble()) == 0
            else java.util.Objects.equals(a, b)
    }
}
