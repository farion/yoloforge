package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

fun settingsValueGrants(catalog: JsonObject, factory: Boolean): ProjectValueGrants {
    val projects = if (factory) catalog.settingsEntries("projects") else emptyList()
    return ProjectValueGrants(
        (catalog["agents"] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content },
        (catalog["workflows"] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content },
        projects.map { it.string("id") },
        projects.associate { it.string("id") to it.string("name") },
    )
}

fun settingsValueEntry(entry: JsonObject): ProjectValueEntry {
    val kind = ProjectValueKind.entries.first { it.wireName == entry.string("kind") }
    val grants = entry.objectAt("grants")
    fun ids(key: String) =
        (grants[key] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content }
    return ProjectValueEntry(
        kind,
        entry.string("key"),
        entry.string("description"),
        if (kind == ProjectValueKind.SECRET) "" else entry.string("value"),
        ProjectValueGrants(ids("agents"), ids("workflows"), ids("projects")),
        entry.settingsBoolean("shadows_factory"),
    )
}

@Composable
fun ValueSettingsList(
    document: SettingsDocument,
    add: (ProjectValueKind) -> Unit,
    edit: (ProjectValueEntry) -> Unit,
    remove: (String) -> Unit,
) {
    SettingsColumn {
        ProjectValueKind.entries.forEach { kind ->
            SettingsHeading(kind.section)
            TextButton({ add(kind) }) { SettingsText("${kind.label} hinzufügen") }
            document.draft
                ?.settingsEntries()
                .orEmpty()
                .map(::settingsValueEntry)
                .filter { it.kind == kind }
                .forEach { entry ->
                    SettingsLink(
                        entry.key,
                        entry.description +
                            if (entry.shadowsFactory) " · Überschreibt Factory-Eintrag" else "",
                    ) {
                        edit(entry)
                    }
                    TextButton({ remove(entry.key) }) { SettingsText("Löschen") }
                }
        }
        document.error?.let { Text(it) }
    }
}
