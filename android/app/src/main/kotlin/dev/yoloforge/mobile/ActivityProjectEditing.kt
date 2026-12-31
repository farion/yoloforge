package dev.yoloforge.mobile

import android.content.Intent
import android.widget.LinearLayout
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.res.painterResource
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

fun MainActivity.projectEditor(project: JSONObject?) {
    val entry =
        ProjectConfigurationEntry.from(project) { candidate ->
            records(snapshot?.optJSONArray("projects")).any { it === candidate }
        }
    when (entry) {
        ProjectConfigurationEntry.Add -> projectAddChoice()
        ProjectConfigurationEntry.LoadDetails ->
            loadProjectDetail(requireNotNull(project), ::showProjectConfigurationEditor)
        ProjectConfigurationEntry.Edit -> showProjectConfigurationEditor(requireNotNull(project))
    }
}

private fun MainActivity.showProjectConfigurationEditor(project: JSONObject) {
    val path = projectPath(project)
    val key =
        try {
            api().base + path
        } catch (_: Exception) {
            toast("Bitte zuerst anmelden.")
            return
        }
    val state = projectConfiguration.editor(key, project.configurationSnapshot())
    screen("Projekteinstellungen", { returnToProjectMenu() }, project)
    collectionContent(
        labels = listOf("Projektname", "Kürzel", "Repository", "Basisbranch", "Werte und Secrets")
    ) {
        ProjectEditorScreen(state) {
            CollectionAction("Werte und Secrets") { projectValues(project) }
            CollectionAction("Models / Reasoning") { projectModelOptions(project) }
        }
    }
    projectCreateFooter(
        "Speichern",
        save@{
            try {
                val body = state.submit(UUID.randomUUID().toString())?.toJson() ?: return@save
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
        AndroidProjectAddScreen { projectCreateWizard(false) }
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
    val configuration = projectConfiguration
    val draft = configuration.create(server)
    screen(
        "Neues Projekt",
        { if (second) projectCreateWizard(false) else projectAddChoice() },
        null,
    )
    if (!second) {
        val resolver = applicationContext.contentResolver
        val repository = ProjectLogoRepository { resolver.openInputStream(it) }
        collectionContent(labels = listOf("Name", "Projektkürzel", "Projektlogo (optional)")) {
            ProjectCreationScreen(draft, projectLogoPreview(draft.logo)) {
                documents.projectLogoPicker = { uri ->
                    configuration.importLogo(draft) { repository.read(uri) }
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
            { if (draft.canContinue()) projectCreateWizard(true) },
            null,
        ) {
            !draft.logoLoading
        }
    } else {
        collectionContent {
            ProjectLocalCopyNotice(
                "Lokale Git-Kopien werden in der Desktop-GUI angelegt und synchronisiert. Die Android-App hat keinen lokalen Git-Sync. Du kannst das Projekt jetzt ohne lokale Kopie anlegen und sie später am Desktop hinzufügen."
            )
        }
        projectCreateFooter(
            "Projekt anlegen",
            save@{
                try {
                    val body = draft.submit(UUID.randomUUID().toString())?.toJson() ?: return@save
                    write("POST", "/v1/projects", body)
                } catch (_: Exception) {
                    toast("Projekt konnte nicht gespeichert werden.")
                }
            },
            back = { projectCreateWizard(false) },
        )
    }
}

@Composable
internal fun AndroidProjectAddScreen(create: () -> Unit) {
    ProjectAddScreen(
        painterResource(R.drawable.ic_plus),
        painterResource(R.drawable.ic_folder_simple),
        create,
    )
}

@Composable
private fun projectLogoPreview(logo: ProjectLogoPayload?): ImageBitmap? {
    val preview by
        produceState<ImageBitmap?>(null, logo) {
            value =
                withContext(Dispatchers.IO) {
                    logo?.let { decodeProjectLogo(it.pngBase64)?.asImageBitmap() }
                }
        }
    return preview
}

private fun MainActivity.projectCreateFooter(
    caption: String,
    next: () -> Unit,
    back: (() -> Unit)?,
    enabled: () -> Boolean = { true },
) {
    val footer =
        CollectionContent(this).apply {
            show(listOf(caption) + if (back == null) emptyList() else listOf("Zurück")) {
                ProjectConfigurationFooter(caption, next, back, enabled())
            }
        }
    surface.addView(footer, surface.indexOfChild(pageBody) + 1, LinearLayout.LayoutParams(-1, -2))
}
