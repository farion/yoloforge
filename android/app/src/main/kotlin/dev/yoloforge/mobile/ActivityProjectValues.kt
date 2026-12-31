package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.UUID
import org.json.JSONObject

internal fun MainActivity.projectValues(project: JSONObject) {
    screen("Werte und Secrets", { projectEditor(project) }, project)
    val path = projectPath(project) + "/values"
    collectionContent {
        val state by projectValuesModel.state.collectAsStateWithLifecycle()
        ProjectValuesScreen(
            state,
            stringResource(R.string.values_load_failed),
            { projectValuePainter(it) },
            { catalog, kind -> valueEditor(project, catalog, null, kind) },
            { catalog, entry -> valueEditor(project, catalog, entry, entry.kind) },
            { key -> valueDelete(project, path, key) },
            { projectValues(project) },
        )
    }
    val client =
        try {
            Result.success(api())
        } catch (failure: Exception) {
            Result.failure(failure)
        }
    projectValuesModel.load(
        { readProjectValues { client.getOrThrow().request("GET", path, null) } },
        valueScope(project),
    )
}

@Composable
internal fun projectValuePainter(icon: ProjectValueIcon) =
    painterResource(
        when (icon) {
            ProjectValueIcon.ADD -> R.drawable.ic_plus
            ProjectValueIcon.EDIT -> R.drawable.ic_pencil_simple
            ProjectValueIcon.DELETE -> R.drawable.ic_trash
        }
    )

internal fun MainActivity.valueEditor(
    project: JSONObject,
    catalog: ProjectValueGrants,
    entry: ProjectValueEntry?,
    kind: ProjectValueKind,
) {
    val opened = generation
    ProjectValueEditorDialog(
            this,
            catalog,
            entry,
            kind,
            projectPath(project) + "/values",
            ::api,
            valueDialogHost(project, opened),
            valueMutation(project, "edit/${kind.wireName}/${entry?.key.orEmpty()}"),
        )
        .show()
}

internal fun MainActivity.valueDelete(project: JSONObject, path: String, key: String) {
    val opened = generation
    ProjectValueDeleteDialog(
            this,
            key,
            path,
            ::api,
            valueDialogHost(project, opened),
            valueMutation(project, "delete/$key"),
        )
        .show()
}

private fun MainActivity.valueDialogHost(
    project: JSONObject,
    opened: Int,
): ProjectValueMutationDialog.Host {
    val scope = valueScope(project)
    val mutations = projectValueMutations
    return object : ProjectValueMutationDialog.Host {
        override fun saved() {
            mutations.reloaded(scope)
        }

        override fun refreshed() {
            saved()
            if (generation == opened) projectValues(project)
        }

        override fun error(message: String) {
            if (generation == opened) toast(message)
        }
    }
}

private fun MainActivity.valueScope(project: JSONObject): String =
    activeApiBase + ":" + projectPath(project)

private val MainActivity.projectValueMutations: ProjectValueMutationsViewModel
    get() = ViewModelProvider(this)[ProjectValueMutationsViewModel::class.java]

private fun MainActivity.valueMutation(
    project: JSONObject,
    operation: String,
): ProjectValueMutation {
    val scope = valueScope(project)
    val reads = projectValuesModel
    return projectValueMutations.operation("$scope\n$operation") { reads.mutationCompleted(scope) }
}

internal fun MainActivity.toggleProjectPause(project: JSONObject) {
    try {
        write(
            projectPath(project) + "/pause",
            JSONObject()
                .put("request_id", UUID.randomUUID().toString())
                .put("expected_revision", project.getLong("revision"))
                .put("paused", !project.optBoolean("paused")),
        )
    } catch (e: Exception) {
        toast("Projektstatus konnte nicht geändert werden.")
    }
}
