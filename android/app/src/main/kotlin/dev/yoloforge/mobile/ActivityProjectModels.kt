package dev.yoloforge.mobile

import org.json.JSONObject

internal fun MainActivity.projectModelOptions(project: JSONObject) {
    val started = generation
    val id = project.optString("id")
    contentLoading("Models / Reasoning")
    background {
        try {
            val options = DirectOptions.load(api(), id)
            val settings =
                options.projectSettings
                    ?: throw IllegalStateException("Project model settings unavailable")
            ui {
                if (generation != started) return@ui
                loading(false)
                val roles =
                    listOf(
                        "orchestrator",
                        "implementer",
                        "reviewer",
                        "supervisor",
                        "memorizer",
                        "merger",
                    )
                val labels =
                    listOf(
                        "Orchestrator",
                        "Implementer",
                        "Reviewer",
                        "Supervisor",
                        "Memorizer",
                        "Integrator",
                    )
                ChoicePickerDialog(
                        this,
                        "Models / Reasoning",
                        labels,
                        0,
                        true,
                        null,
                        { roleIndex ->
                            val role = roles[roleIndex]
                            val selected = settings.optJSONObject("roles")?.optJSONObject(role)
                            val models = options.models.toMutableList()
                            var index =
                                models.indexOfFirst { model ->
                                    ModelLabels.sameSelection(model.value, selected)
                                }
                            if (index < 0 && selected != null) {
                                models.add(
                                    DirectOptions.Model(
                                        options
                                            .access(selected)
                                            ?.label(selected.optString("model_id"))
                                            ?: ModelLabels.label(selected, "access_id", null),
                                        selected,
                                    )
                                )
                                index = models.lastIndex
                            }
                            if (index < 0) index = 0
                            options.effectiveModel = options.factoryModel(role)
                            val preference =
                                settings.optJSONObject("reasoning")?.optJSONObject(role)
                                    ?: ReasoningOptions.inherit()
                            ModelOptionsDialog(
                                    this,
                                    labels[roleIndex],
                                    options,
                                    models,
                                    index,
                                    preference,
                                    null,
                                    accept@{ choice, reasoning ->
                                        if (generation != started) return@accept
                                        val changed = JSONObject(settings.toString())
                                        val roleSettings =
                                            changed.optJSONObject("roles")
                                                ?: JSONObject().also { changed.put("roles", it) }
                                        roleSettings.put(
                                            role,
                                            models[choice].value ?: JSONObject.NULL,
                                        )
                                        val preferences =
                                            changed.optJSONObject("reasoning")
                                                ?: JSONObject().also {
                                                    changed.put("reasoning", it)
                                                }
                                        if (reasoning.optString("mode") == "inherit")
                                            preferences.remove(role)
                                        else preferences.put(role, reasoning)
                                        write(
                                            "PUT",
                                            "/v1/projects/$id/models",
                                            newRequest().put("settings", changed),
                                        )
                                    },
                                )
                                .show()
                        },
                    )
                    .show()
            }
        } catch (_: Exception) {
            ui {
                if (generation == started) {
                    loading(false)
                    toast(getString(R.string.project_models_load_failed))
                }
            }
        }
    }
}
