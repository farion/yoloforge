package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Android wire boundary: keep drafts raw and preserve the schema's picker value types. */
internal class FormModel(schemas: JSONArray, draft: JSONObject?) {
    val state = FormState(schemas.length()) { schemas.getJSONObject(it).field(draft) }

    fun draft(): JSONObject =
        JSONObject().apply { for (field in state.fields) put(field.key, wire(field.draft())) }

    fun answer(): JSONObject =
        JSONObject().apply { for ((key, value) in state.answer()) put(key, wire(value)) }

    private fun wire(value: Any?): Any =
        when (value) {
            null -> JSONObject.NULL
            is List<*> -> JSONArray(value)
            else -> value
        }
}

private fun Any?.scalar() = takeUnless { it === JSONObject.NULL }

private fun JSONObject.field(draft: JSONObject?): FormFieldUi {
    val key = getString("key")
    val type = getString("type")
    val initial = if (draft != null && draft.has(key)) draft.opt(key) else opt("default")
    return FormFieldUi(
        key,
        type,
        initial =
            if (type == "multiselect" && initial is JSONArray)
                List(initial.length(), initial::getString)
            else initial.scalar(),
        title = optString("title", key),
        description = optString("description"),
        required = optBoolean("required"),
        hidden = optBoolean("hidden"),
        custom = optBoolean("custom"),
        length = optInt("minLength", 0)..optInt("maxLength", Int.MAX_VALUE),
        minimum = optDouble("minimum", -Double.MAX_VALUE),
        maximum = optDouble("maximum", Double.MAX_VALUE),
        minItems = optDouble("minItems").takeIf { it.isFinite() }?.toInt(),
        maxItems = optInt("maxItems", Int.MAX_VALUE),
        conditions =
            records("when") {
                FormCondition(it.optString("key"), it.optString("op"), it.opt("value").scalar())
            },
        options =
            records("options") {
                val value = if (type == "multiselect") it.getString("value") else it.get("value")
                FormOptionUi(
                    value.scalar(),
                    it.optString("label", it.optString("value")),
                    it.optString("description"),
                )
            },
    )
}

private fun <T> JSONObject.records(key: String, read: (JSONObject) -> T): List<T> {
    val array = optJSONArray(key) ?: return emptyList()
    return List(array.length()) { read(array.getJSONObject(it)) }
}
