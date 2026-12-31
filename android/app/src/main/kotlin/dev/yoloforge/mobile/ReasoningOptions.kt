package dev.yoloforge.mobile

import org.json.JSONObject

/** Native IDs only; model selection and reasoning inheritance are independent. */
internal object ReasoningOptions {
    fun inherit(): JSONObject = JSONObject().put("mode", "inherit")

    fun modelDefault(): JSONObject = JSONObject().put("mode", "model_default")

    fun variant(id: String): JSONObject = JSONObject().put("mode", "variant").put("id", id)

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
        factory: FactoryModelSettings?,
        role: String = "implementer",
    ): JSONObject =
        listOf(value, project?.optJSONObject("reasoning")?.optJSONObject(role)).firstOrNull {
            it != null && it.optString("mode", "inherit") != "inherit"
        }
            ?: when (val preference = factory?.preference(role)) {
                is ModelReasoning.Variant -> variant(preference.id)
                else -> modelDefault()
            }
}
