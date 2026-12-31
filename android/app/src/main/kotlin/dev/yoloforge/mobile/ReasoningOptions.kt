package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Native IDs only; model selection and reasoning inheritance are independent. */
internal object ReasoningOptions {
    fun inherit(): JSONObject = JSONObject().put("mode", "inherit")

    fun modelDefault(): JSONObject = JSONObject().put("mode", "model_default")

    fun variant(id: String): JSONObject = JSONObject().put("mode", "variant").put("id", id)

    fun variants(accesses: JSONArray?, model: JSONObject?): List<String> {
        if (model == null) return emptyList()
        val access =
            IntentFlow.records(accesses).firstOrNull {
                it.optString("id") == model.optString("access_id")
            }
        val values =
            access
                ?.optJSONObject("details")
                ?.optJSONObject(model.optString("model_id"))
                ?.optJSONArray("variants")
        return (0 until (values?.length() ?: 0)).map { values!!.getString(it) }
    }

    fun normalize(value: JSONObject, variants: List<String>): JSONObject =
        if (value.optString("mode") == "variant" && value.optString("id") !in variants)
            modelDefault()
        else value

    fun choices(variants: List<String>): List<JSONObject> =
        listOf(inherit(), modelDefault()) + variants.map(::variant)

    fun label(
        value: JSONObject?,
        inherit: String = "Erben",
        modelDefault: String = "Modellstandard",
    ): String =
        when (value?.optString("mode")) {
            "variant" -> value.optString("id")
            "model_default" -> modelDefault
            else -> inherit
        }

    fun effective(
        value: JSONObject?,
        project: JSONObject?,
        factory: JSONObject?,
        role: String = "implementer",
    ): JSONObject =
        listOf(
                value,
                project?.optJSONObject("reasoning")?.optJSONObject(role),
                factory?.optJSONObject("reasoning")?.optJSONObject(role),
                factory?.optJSONObject("reasoning")?.optJSONObject("default"),
            )
            .firstOrNull { it != null && it.optString("mode", "inherit") != "inherit" }
            ?: modelDefault()
}
