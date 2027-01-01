package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

enum class ProjectValueKind(val wireName: String, val label: String, val section: String) {
    VALUE("value", "Wert", "Werte"),
    SECRET("secret", "Secret", "Secrets"),
}

data class ProjectValueGrants(
    val agents: List<String> = emptyList(),
    val workflows: List<String> = emptyList(),
    val projects: List<String> = emptyList(),
    val projectNames: Map<String, String> = emptyMap(),
)

class ProjectValueEntry(
    val kind: ProjectValueKind,
    val key: String,
    val description: String,
    value: String = "",
    val grants: ProjectValueGrants = ProjectValueGrants(),
    val shadowsFactory: Boolean = false,
) {
    val value = if (kind == ProjectValueKind.SECRET) "" else value
}

data class ProjectValuesData(
    val entries: List<ProjectValueEntry> = emptyList(),
    val catalog: ProjectValueGrants = ProjectValueGrants(),
)

/** Volatile submission; diagnostic formatting must not include the value. */
class ProjectValueSubmission
internal constructor(
    val key: String,
    val kind: ProjectValueKind,
    val description: String,
    val grants: ProjectValueGrants,
    val value: String?,
)

enum class ProjectValueField {
    KEY,
    DESCRIPTION,
    VALUE,
}

internal data class ValueGrant(
    val label: String,
    val ids: List<String>,
    val activeIds: List<String>,
) {
    val selected: Boolean
        get() = activeIds.isNotEmpty()

    fun toggle(checked: Boolean): ValueGrant = copy(activeIds = if (checked) ids else emptyList())
}

internal fun valueGrantChoices(
    options: List<String>,
    active: List<String>,
    label: (String) -> String,
): List<ValueGrant> {
    val selected = active.toSet()
    return options.groupBy(label).map { (name, ids) ->
        ValueGrant(name, ids, ids.filter(selected::contains))
    }
}

private fun projectValueAgentName(role: String): String =
    when (role) {
        "implementer" -> "Implementer"
        "reviewer" -> "Reviewer"
        "merger",
        "integrator" -> "Integrator"
        "direct" -> "Chat"
        "release-agent" -> "Projekt-Engineer"
        "supervisor" -> "Supervisor"
        "orchestrator",
        "orchestrator-question" -> "Orchestrator"
        "memorizer",
        "orchestrator-memory" -> "Memorizer"
        else -> role
    }

/** Volatile dialog state: neither values nor secrets enter saved instance state or the outbox. */
class ProjectValueEditor(
    catalog: ProjectValueGrants,
    entry: ProjectValueEntry?,
    val kind: ProjectValueKind,
) {
    val create = entry == null
    val secret = kind == ProjectValueKind.SECRET
    val oldKey = entry?.key.orEmpty()
    val title = kind.label + if (create) " hinzufügen" else " bearbeiten"
    var key by mutableStateOf(oldKey)
    var description by mutableStateOf(entry?.description.orEmpty())
    var value by mutableStateOf(if (secret) "" else entry?.value.orEmpty())
    var replace by mutableStateOf(false)
        private set

    fun replaceSecret(enabled: Boolean) {
        replace = enabled
        if (!enabled) clearValue()
    }

    fun clearValue() {
        value = ""
    }

    internal var agents by
        mutableStateOf(
            valueGrantChoices(
                catalog.agents,
                entry?.grants?.agents.orEmpty(),
                ::projectValueAgentName,
            )
        )
    internal var workflows by
        mutableStateOf(
            valueGrantChoices(catalog.workflows, entry?.grants?.workflows.orEmpty()) { it }
        )
    internal var projects by
        mutableStateOf(
            valueGrantChoices(catalog.projects, entry?.grants?.projects.orEmpty()) {
                catalog.projectNames[it] ?: it
            }
        )
    val sendValue: Boolean
        get() = !secret || create || replace

    fun validate(): Map<ProjectValueField, String> = buildMap {
        if (!key.matches(projectValueKey))
            put(
                ProjectValueField.KEY,
                "Mit A–Z beginnen; nur Großbuchstaben, Ziffern und _ (max. 64 Zeichen).",
            )
        if (TextPolicy.trim(description).isEmpty())
            put(ProjectValueField.DESCRIPTION, "Beschreibung fehlt.")
        if (secret && sendValue && value.isEmpty()) put(ProjectValueField.VALUE, "Secret fehlt.")
    }

    fun submission(): ProjectValueSubmission =
        ProjectValueSubmission(
            key,
            kind,
            description,
            ProjectValueGrants(
                agents.flatMap { it.activeIds },
                workflows.flatMap { it.activeIds },
                projects.flatMap { it.activeIds },
            ),
            if (sendValue) value else null,
        )
}

private val projectValueKey = Regex("[A-Z][A-Z0-9_]{0,63}")
