package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@Composable
fun FactorySkillSettings(
    document: SettingsDocument,
    editor: SettingsEntryEditor,
    create: (JsonObject?) -> Unit,
    submit: () -> Unit,
    chooseFiles: (Boolean) -> Unit,
) {
    if (editor.title != null) {
        SettingsEntryLayout(editor, submit) {
            EntryInput(editor, "id", "Skill-ID")
            EntryInput(editor, "name", "Name")
            EntryInput(editor, "description", "Beschreibung")
            TextButton({ chooseFiles(false) }, enabled = !editor.busy) {
                SettingsText("SKILL.md auswählen …")
            }
            TextButton({ chooseFiles(true) }, enabled = !editor.busy) {
                SettingsText("Skill-Verzeichnis auswählen …")
            }
            editor.draft.settingsObject("files").keys.sorted().forEach { Text(it) }
            SettingsText("Neue Versionen behalten bestehende Projektfreigaben unverändert bei.")
        }
    } else {
        SettingsColumn {
            SettingsHeading("FACTORY-SKILLS")
            TextButton({ create(null) }) { SettingsText("Skill importieren") }
            document.draft?.settingsEntries().orEmpty().forEach { skill ->
                val reference = skill.objectAt("reference")
                SettingsLink(
                    "${skill.string("name")} · Version ${reference.string("version")}",
                    skill.string("description"),
                ) {
                    create(skill)
                }
            }
        }
    }
}

@Composable
fun ProjectSkillSettings(document: SettingsDocument, catalog: JsonArray) {
    val draft = document.draft ?: return
    val granted = (draft["factory_skills"] as? JsonArray).orEmpty()
    SettingsColumn {
        SettingsHeading("FACTORY-SKILLS FREIGEBEN")
        val skills = catalog.mapNotNull { it as? JsonObject }
        skills
            .groupBy { it.objectAt("reference").string("id") }
            .forEach { (_, versions) ->
                versions.forEach { entry ->
                    val reference = entry.objectAt("reference")
                    SettingsCheck(
                        "${entry.string("name")} · Version ${reference.string("version")}",
                        reference in granted,
                    ) { checked ->
                        val remaining =
                            granted.filterNot { (it as? JsonObject)?.get("id") == reference["id"] }
                        document.edit(
                            "factory_skills",
                            JsonArray(if (checked) remaining + reference else remaining),
                        )
                    }
                }
            }
        SettingsHeading("REPOSITORY-SKILLS")
        val repo =
            (draft["repo_skills"] as? JsonArray).orEmpty().joinToString("\n") {
                (it as JsonPrimitive).content
            }
        SettingsInput(
            "Skill-IDs",
            repo,
            { input ->
                document.edit(
                    "repo_skills",
                    JsonArray(
                        input.lines().filter { it.isNotBlank() }.map { JsonPrimitive(it.trim()) }
                    ),
                )
            },
            help = "Eine ID je Zeile aus .opencode/skills im Basisbranch des Projekts.",
        )
    }
}
