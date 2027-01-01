package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import dev.yoloforge.mobile.resources.*
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.jetbrains.compose.resources.stringResource

val administrationRoles =
    listOf("orchestrator", "implementer", "reviewer", "supervisor", "memorizer", "merger")

private val roleNames =
    mapOf(
        "default" to "Standardmodell",
        "orchestrator" to "Orchestrator",
        "implementer" to "Implementer",
        "reviewer" to "Reviewer",
        "supervisor" to "Supervisor",
        "memorizer" to "Memorizer",
        "merger" to "Integrator",
    )

@Composable
fun ModelAdministrationScreen(document: SettingsDocument, factory: JsonObject, project: Boolean) {
    val draft = document.draft ?: return
    val catalog = FactoryModelSettings.decode(factory.toString()) ?: return
    val inheritLabel = settingsLabel("Standard übernehmen")
    val modelDefaultLabel = settingsLabel("Modellstandard")
    val unconfiguredLabel = settingsLabel("Nicht konfiguriert")
    val selections =
        listOf<JsonObject?>(null) +
            catalog.accesses.flatMap { access ->
                access.models.map { model ->
                    JsonObject(
                        mapOf(
                            "access_id" to JsonPrimitive(access.id),
                            "model_id" to JsonPrimitive(model),
                        )
                    )
                }
            }
    val roles = if (project) administrationRoles else listOf("default") + administrationRoles
    SettingsColumn {
        roles.forEach { role ->
            SettingsHeading(roleNames.getValue(role))
            val selected =
                (if (role == "default") draft["default_model"] else draft.objectAt("roles")[role])
                    as? JsonObject
            val inherited =
                if (project)
                    factory.objectAt("roles")[role] as? JsonObject
                        ?: factory["default_model"] as? JsonObject
                else draft["default_model"] as? JsonObject
            fun label(selection: JsonObject?): String {
                if (selection == null)
                    return "Default (${modelLabel(inherited, catalog, unconfiguredLabel)})"
                return modelLabel(selection, catalog, unconfiguredLabel)
            }
            SettingsChoice(
                "Modell",
                selected,
                (selections + listOfNotNull(selected)).distinct(),
                ::label,
            ) {
                if (role == "default") document.edit("default_model", it ?: JsonNull)
                else
                    document.edit(
                        "roles",
                        JsonObject(draft.objectAt("roles") + (role to (it ?: JsonNull))),
                    )
            }
            val effective = selected ?: inherited
            val access = catalog.accesses.find { it.id == effective?.string("access_id") }
            val variants = access?.details?.get(effective?.string("model_id"))?.variants.orEmpty()
            val preference = draft.objectAt("reasoning")[role] as? JsonObject
            val mode = preference?.string("mode") ?: "inherit"
            val active = if (mode == "variant") preference?.string("id").orEmpty() else mode
            SettingsChoice(
                "Reasoning",
                active,
                (listOf("inherit", "model_default") + variants + active).distinct(),
                {
                    when (it) {
                        "inherit" -> inheritLabel
                        "model_default" -> modelDefaultLabel
                        else -> it
                    }
                },
            ) {
                val preferences = draft.objectAt("reasoning").toMutableMap()
                if (it == "inherit") preferences.remove(role)
                else
                    preferences[role] =
                        if (it == "model_default") JsonObject(mapOf("mode" to JsonPrimitive(it)))
                        else
                            JsonObject(
                                mapOf("mode" to JsonPrimitive("variant"), "id" to JsonPrimitive(it))
                            )
                document.edit("reasoning", JsonObject(preferences))
            }
            Text(
                stringResource(
                    Res.string.settings_effective_model,
                    modelLabel(effective, catalog, unconfiguredLabel),
                )
            )
        }
    }
}

private fun modelLabel(
    selection: JsonObject?,
    catalog: FactoryModelSettings,
    unconfigured: String,
): String {
    if (selection == null) return unconfigured
    val model = selection.string("model_id")
    val provider = selection.string("access_id")
    return catalog.accesses.find { it.id == provider }?.label(model) ?: "$model / $provider"
}
