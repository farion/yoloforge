package dev.yoloforge.mobile

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import org.json.JSONObject

internal class ProjectConfigurationViewModel : ViewModel() {
    val configuration = ProjectConfiguration(viewModelScope)
}

internal fun JSONObject.configurationSnapshot() =
    ProjectConfigurationSnapshot(
        ProjectEditorValues(
            ProjectIdentityValues(optString("name"), optString("key")),
            optString("repository"),
            optString("base_branch"),
            optBoolean("cross_project_logs", false),
        ),
        runCatching { getLong("revision") }.getOrNull(),
    )

internal fun ProjectConfigurationUpdate.toJson(): JSONObject =
    projectConfigurationBody(requestId, values.identity, values.repository, values.branch)
        .put("expected_revision", expectedRevision)
        .put("cross_project_logs", values.crossProjectLogs)

internal fun ProjectConfigurationCreation.toJson(): JSONObject =
    projectConfigurationBody(requestId, identity, repository, branch).also { body ->
        logo?.let { body.put("logo", JSONObject().put("png_base64", it.pngBase64)) }
    }

private fun projectConfigurationBody(
    requestId: String,
    identity: ProjectIdentityValues,
    repository: String,
    branch: String,
): JSONObject =
    JSONObject()
        .put("request_id", requestId)
        .put("name", identity.name)
        .put("repository", repository)
        .put("base_branch", branch)
        .also { if (identity.key.isNotEmpty()) it.put("key", identity.key) }
