package dev.yoloforge.mobile

import android.content.Intent
import android.widget.LinearLayout
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import java.util.UUID
import org.json.JSONObject

fun MainActivity.projectEditor(project: JSONObject?) {
    if (project == null) {
        projectAddChoice()
        return
    }
    if (records(snapshot?.optJSONArray("projects")).any { it === project }) {
        loadProjectDetail(project, { projectEditor(it) })
        return
    }
    val path = projectPath(project)
    val key =
        try {
            api().base + path
        } catch (_: Exception) {
            toast("Bitte zuerst anmelden.")
            return
        }
    val state = projectConfiguration.editor(key, project)
    screen("Projekteinstellungen", { returnToProjectMenu() }, project)
    collectionContent(
        labels = listOf("Projektname", "Kürzel", "Repository", "Basisbranch", "Werte und Secrets")
    ) {
        ProjectEditorScreen(state, models = { projectModelOptions(project) }) {
            projectValues(project)
        }
    }
    projectCreateFooter(
        "Speichern",
        save@{
            try {
                val body =
                    state.body(UUID.randomUUID().toString(), project.getLong("revision"))
                        ?: return@save
                write("PATCH", path, body)
            } catch (_: Exception) {
                toast("Projekt konnte nicht gespeichert werden.")
            }
        },
        null,
    )
}

internal fun MainActivity.projectAddChoice() {
    screen("Projekt hinzufügen", { returnToProjectMenu() }, null)
    collectionContent(labels = listOf("Neues Projekt", "Lokalen Ordner importieren")) {
        ProjectAddScreen { projectCreateWizard(false) }
    }
}

internal fun MainActivity.projectCreateWizard(second: Boolean) {
    val server =
        try {
            api().base
        } catch (_: Exception) {
            toast("Bitte zuerst anmelden.")
            return
        }
    val draft = projectConfiguration.create(server)
    screen(
        "Neues Projekt",
        { if (second) projectCreateWizard(false) else projectAddChoice() },
        null,
    )
    if (!second) {
        val resolver = applicationContext.contentResolver
        val repository = ProjectLogoRepository { resolver.openInputStream(it) }
        collectionContent(labels = listOf("Name", "Projektkürzel", "Projektlogo (optional)")) {
            ProjectCreationScreen(draft) {
                documents.projectLogoPicker = { uri ->
                    projectConfiguration.importLogo(draft) { repository.read(uri) }
                }
                launchDocument(
                    Intent(Intent.ACTION_OPEN_DOCUMENT)
                        .setType("image/*")
                        .addCategory(Intent.CATEGORY_OPENABLE),
                    16,
                )
            }
        }
        projectCreateFooter(
            "Weiter",
            save@{
                if (!draft.logoLoading && draft.identity.validate() != null)
                    projectCreateWizard(true)
            },
            null,
        ) {
            !draft.logoLoading
        }
    } else {
        collectionContent { ProjectLocalCopyNotice() }
        projectCreateFooter(
            "Projekt anlegen",
            save@{
                try {
                    val body = draft.body(UUID.randomUUID().toString()) ?: return@save
                    write("POST", "/v1/projects", body)
                } catch (_: Exception) {
                    toast("Projekt konnte nicht gespeichert werden.")
                }
            },
            back = { projectCreateWizard(false) },
        )
    }
}

internal fun MainActivity.projectCreateFooter(
    caption: String,
    next: () -> Unit,
    back: (() -> Unit)?,
    enabled: () -> Boolean = { true },
) {
    val footer =
        CollectionContent(this).apply {
            show(listOf(caption) + if (back == null) emptyList() else listOf("Zurück")) {
                HorizontalDivider(color = Color(FactoryStyle.LINE))
                Row(
                    Modifier.fillMaxWidth()
                        .background(Color(FactoryStyle.SHELL))
                        .padding(horizontal = 14.dp, vertical = 12.dp),
                    horizontalArrangement = Arrangement.End,
                ) {
                    if (back != null) TextButton(onClick = back) { Text("Zurück") }
                    Button(onClick = next, shape = FactoryControlShape, enabled = enabled()) {
                        Text(caption)
                    }
                }
            }
        }
    surface.addView(footer, surface.indexOfChild(pageBody) + 1, LinearLayout.LayoutParams(-1, -2))
}
