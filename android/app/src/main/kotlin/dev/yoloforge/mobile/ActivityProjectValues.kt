package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.UUID
import org.json.JSONObject

internal fun MainActivity.projectValues(project: JSONObject) {
    screen("Werte und Secrets", { projectEditor(project) }, project)
    val path: String = projectPath(project) + "/values"
    collectionContent {
        val state by projectValuesModel.state.collectAsStateWithLifecycle()
        ProjectValuesScreen(
            state,
            { data, kind -> valueEditor(project, data, null, kind) },
            { data, entry, kind -> valueEditor(project, data, entry, kind) },
            { key -> valueDelete(project, path, key) },
            { projectValues(project) },
        )
    }
    val repository =
        try {
            val client = api()
            ProjectValuesRepository { client.request("GET", path, null) }
        } catch (failure: Exception) {
            ProjectValuesRepository { throw failure }
        }
    projectValuesModel.load(repository::load, valueScope(project))
}

internal fun MainActivity.valueEditor(
    project: JSONObject,
    data: JSONObject,
    entry: JSONObject?,
    kind: String,
) {
    val opened = generation
    ProjectValueEditorDialog(
            this,
            data,
            entry,
            kind,
            projectPath(project) + "/values",
            ProjectValueMutationDialog.Client { this.api() },
            valueDialogHost(project, opened),
            valueMutation(project, "edit/$kind/" + entry?.optString("key").orEmpty()),
        )
        .show()
}

internal fun MainActivity.valueDelete(project: JSONObject, path: String, key: String) {
    val opened = generation
    ProjectValueDeleteDialog(
            this,
            key,
            path,
            ProjectValueMutationDialog.Client { this.api() },
            valueDialogHost(project, opened),
            valueMutation(project, "delete/$key"),
        )
        .show()
}

internal fun MainActivity.valueDialogHost(
    project: JSONObject,
    opened: Int,
): ProjectValueMutationDialog.Host {
    val scope = valueScope(project)
    return object : ProjectValueMutationDialog.Host {
        override fun saved() {
            androidx.lifecycle
                .ViewModelProvider(this@valueDialogHost)[ProjectValueMutationsViewModel::class.java]
                .reloaded(scope)
        }

        override fun refreshed() {
            androidx.lifecycle
                .ViewModelProvider(this@valueDialogHost)[ProjectValueMutationsViewModel::class.java]
                .reloaded(scope)
            if (generation == opened) projectValues(project)
        }

        override fun error(message: String) {
            if (generation == opened) toast(message)
        }
    }
}

private fun MainActivity.valueScope(project: JSONObject): String =
    activeApiBase + ":" + projectPath(project)

private fun MainActivity.valueMutation(
    project: JSONObject,
    operation: String,
): ProjectValueMutation {
    val scope = valueScope(project)
    val reads = projectValuesModel
    return androidx.lifecycle
        .ViewModelProvider(this)[ProjectValueMutationsViewModel::class.java]
        .operation("$scope\n$operation") { reads.mutationCompleted(scope) }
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
