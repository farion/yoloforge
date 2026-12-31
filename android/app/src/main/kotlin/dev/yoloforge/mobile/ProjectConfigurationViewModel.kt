package dev.yoloforge.mobile

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.json.JSONObject

internal data class ProjectIdentityValues(val name: String, val key: String)

private data class ProjectSubmission(val id: String, val values: List<String>)

internal class ProjectIdentityState(name: String = "", key: String = "") {
    val name = TextFieldState(name)
    val key = TextFieldState(key)
    val errors = mutableStateMapOf<String, String>()

    fun validate(): ProjectIdentityValues? {
        errors.clear()
        val title = TextPolicy.trim(name.text.toString())
        val prefix = TextPolicy.trim(key.text.toString()).uppercase()
        if (title.isEmpty()) {
            errors["name"] = "Projektname fehlt."
            return null
        }
        if (prefix.isNotEmpty() && !prefix.matches(Regex("[A-Z][A-Z0-9]{0,9}"))) {
            errors["key"] = "1–10 Buchstaben oder Ziffern, beginnend mit einem Buchstaben."
            return null
        }
        return ProjectIdentityValues(title, prefix)
    }
}

internal class ProjectEditorState(project: JSONObject) {
    val identity = ProjectIdentityState(project.optString("name"), project.optString("key"))
    val repository = TextFieldState(project.optString("repository"))
    val branch = TextFieldState(project.optString("base_branch"))
    var crossProjectLogs by mutableStateOf(project.optBoolean("cross_project_logs", false))
    private var revision = project.optLong("revision")

    fun refreshLogAccess(project: JSONObject) {
        if (revision != project.optLong("revision")) {
            revision = project.optLong("revision")
            crossProjectLogs = project.optBoolean("cross_project_logs", false)
        }
    }

    val errors = mutableStateMapOf<String, String>()
    private var submitted: ProjectSubmission? = null

    private fun current() =
        listOf(
            identity.name.text.toString(),
            identity.key.text.toString(),
            repository.text.toString(),
            branch.text.toString(),
            crossProjectLogs.toString(),
        )

    fun canComplete(requestId: String) = submitted == ProjectSubmission(requestId, current())

    fun body(requestId: String, revision: Long): JSONObject? {
        errors.clear()
        val values = identity.validate() ?: return null
        val repo = TextPolicy.trim(repository.text.toString())
        val base = TextPolicy.trim(branch.text.toString())
        if (repo.isEmpty()) {
            errors["repository"] = "Repository fehlt."
            return null
        }
        if (base.isEmpty()) {
            errors["branch"] = "Basisbranch fehlt."
            return null
        }
        return JSONObject()
            .put("request_id", requestId)
            .put("name", values.name)
            .put("repository", repo)
            .put("base_branch", base)
            .put("expected_revision", revision)
            .put("cross_project_logs", crossProjectLogs)
            .also {
                if (values.key.isNotEmpty()) it.put("key", values.key)
                submitted = ProjectSubmission(requestId, current())
            }
    }
}

internal class ProjectCreationState(val server: String) {
    val identity = ProjectIdentityState()
    var logo by mutableStateOf<JSONObject?>(null)
    var logoLoading by mutableStateOf(false)
        internal set

    var logoError by mutableStateOf<String?>(null)
        internal set

    var requestId: String? = null
        private set

    private var submitted: ProjectSubmission? = null

    private fun current() =
        listOf(
            identity.name.text.toString(),
            identity.key.text.toString(),
            logo?.toString().orEmpty(),
        )

    fun canComplete(id: String) = !logoLoading && submitted == ProjectSubmission(id, current())

    fun body(id: String): JSONObject? {
        val values = identity.validate() ?: return null
        if (logoLoading) return null
        return JSONObject()
            .put("request_id", id)
            .put("name", values.name)
            .put("repository", "factory:managed")
            .put("base_branch", "main")
            .also {
                if (values.key.isNotEmpty()) it.put("key", values.key)
                logo?.let { image -> it.put("logo", image) }
                requestId = id
                submitted = ProjectSubmission(id, current())
            }
    }
}

/** Screen-independent canonical drafts. No Activity, View, credential or transport ownership. */
internal class ProjectConfigurationViewModel : ViewModel() {
    private val editors = HashMap<String, ProjectEditorState>()
    var creation: ProjectCreationState? = null
        private set

    private var logoJob: Job? = null

    fun editor(key: String, project: JSONObject): ProjectEditorState =
        editors.getOrPut(key) { ProjectEditorState(project) }.also { it.refreshLogAccess(project) }

    fun create(server: String): ProjectCreationState =
        creation?.takeIf { it.server == server }
            ?: ProjectCreationState(server).also {
                logoJob?.cancel()
                logoJob = null
                creation = it
            }

    fun savedEditor(key: String, requestId: String) {
        if (editors[key]?.canComplete(requestId) == true) editors.remove(key)
    }

    fun created(server: String, requestId: String) {
        if (creation?.server == server && creation?.canComplete(requestId) == true) creation = null
    }

    fun importLogo(draft: ProjectCreationState, read: suspend () -> JSONObject) {
        if (creation !== draft || draft.logoLoading) return
        draft.logoLoading = true
        draft.logoError = null
        logoJob =
            viewModelScope.launch {
                try {
                    val logo = read()
                    if (creation === draft) draft.logo = logo
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    if (creation === draft)
                        draft.logoError =
                            "Projektbild konnte nicht geladen werden. Bitte ein PNG, JPEG, WebP oder GIF bis 16 MiB wählen."
                } finally {
                    draft.logoLoading = false
                    if (creation === draft) logoJob = null
                }
            }
    }
}
