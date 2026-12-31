package dev.yoloforge.mobile

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** Read projection of GET /v1/model-settings. Only an explicit empty list or null clears names. */
@Serializable
data class FactoryModelSettings(
    val accesses: List<ModelAccess>,
    @SerialName("default_model") val defaultModel: ModelSelection? = null,
    val roles: Map<String, ModelSelection?> = emptyMap(),
    val reasoning: Map<String, ModelReasoning> = emptyMap(),
) {
    fun model(role: String) = roles[role] ?: defaultModel

    fun preference(role: String): ModelReasoning =
        reasoning[role]?.takeUnless { it == ModelReasoning.Inherit }
            ?: reasoning["default"]?.takeUnless { it == ModelReasoning.Inherit }
            ?: ModelReasoning.ModelDefault

    companion object {
        private val json = Json {
            ignoreUnknownKeys = true
            classDiscriminator = "mode"
        }

        fun decode(body: String): FactoryModelSettings? = json.decodeFromString(body)
    }
}

@Serializable
data class ModelSelection(
    @SerialName("access_id") val accessId: String,
    @SerialName("model_id") val modelId: String,
)

@Serializable
data class ModelAccess(
    val id: String,
    val name: String = id,
    val models: List<String>,
    val details: Map<String, ModelDetails> = emptyMap(),
) {
    fun label(model: String) = "${details[model]?.name ?: model} / $name"
}

@Serializable data class ModelDetails(val name: String, val variants: List<String> = emptyList())

@Serializable
sealed interface ModelReasoning {
    @Serializable @SerialName("inherit") data object Inherit : ModelReasoning

    @Serializable @SerialName("model_default") data object ModelDefault : ModelReasoning

    @Serializable @SerialName("variant") data class Variant(val id: String) : ModelReasoning
}
