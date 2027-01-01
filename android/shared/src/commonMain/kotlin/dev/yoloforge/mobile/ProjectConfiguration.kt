package dev.yoloforge.mobile

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

data class ProjectIdentityValues(val name: String, val key: String)

data class ProjectEditorValues(
    val identity: ProjectIdentityValues,
    val repository: String,
    val branch: String,
    val crossProjectLogs: Boolean,
)

data class ProjectConfigurationSnapshot(val values: ProjectEditorValues, val revision: Long?)

data class ProjectLogoPayload(val pngBase64: String)

data class ProjectConfigurationUpdate(
    val requestId: String,
    val values: ProjectEditorValues,
    val expectedRevision: Long,
)

data class ProjectConfigurationCreation(
    val requestId: String,
    val identity: ProjectIdentityValues,
    val logo: ProjectLogoPayload?,
) {
    val repository = "factory:managed"
    val branch = "main"
}

enum class ProjectConfigurationEntry {
    Add,
    LoadDetails,
    Edit;

    companion object {
        fun <T> from(project: T?, isSummary: (T) -> Boolean) =
            when {
                project == null -> Add
                isSummary(project) -> LoadDetails
                else -> Edit
            }
    }
}

enum class ProjectConfigurationField(internal val message: String) {
    Name("Projektname fehlt."),
    Key("1–10 Buchstaben oder Ziffern, beginnend mit einem Buchstaben."),
    Repository("Repository fehlt."),
    Branch("Basisbranch fehlt."),
}

private data class ProjectSubmission<T>(val requestId: String, val values: T)

private val projectKeyPattern = Regex("[A-Z][A-Z0-9]{0,9}")

class ProjectIdentityState internal constructor(name: String = "", key: String = "") {
    val name = TextFieldState(name)
    val key = TextFieldState(key)
    private var invalidField by mutableStateOf<ProjectConfigurationField?>(null)

    fun error(field: ProjectConfigurationField) = field.takeIf { it == invalidField }?.message

    internal fun input() = ProjectIdentityValues(name.text.toString(), key.text.toString())

    internal fun validate(): ProjectIdentityValues? {
        val title = TextPolicy.trim(name.text.toString())
        val prefix = TextPolicy.trim(key.text.toString()).uppercase()
        invalidField =
            when {
                title.isEmpty() -> ProjectConfigurationField.Name
                prefix.isNotEmpty() && !prefix.matches(projectKeyPattern) ->
                    ProjectConfigurationField.Key
                else -> null
            }
        return if (invalidField == null) ProjectIdentityValues(title, prefix) else null
    }
}

class ProjectEditorState(project: ProjectConfigurationSnapshot) {
    val identity = ProjectIdentityState(project.values.identity.name, project.values.identity.key)
    val repository = TextFieldState(project.values.repository)
    val branch = TextFieldState(project.values.branch)
    var crossProjectLogs by mutableStateOf(project.values.crossProjectLogs)
    private var revision = project.revision
    private var invalidField by mutableStateOf<ProjectConfigurationField?>(null)
    private var submitted: ProjectSubmission<ProjectEditorValues>? = null

    fun error(field: ProjectConfigurationField) = field.takeIf { it == invalidField }?.message

    internal fun refreshLogAccess(project: ProjectConfigurationSnapshot) {
        if ((revision ?: 0L) != (project.revision ?: 0L)) {
            crossProjectLogs = project.values.crossProjectLogs
        }
        revision = project.revision
    }

    private fun current() =
        ProjectEditorValues(
            identity.input(),
            repository.text.toString(),
            branch.text.toString(),
            crossProjectLogs,
        )

    val values: ProjectEditorValues
        get() = current()

    internal fun canComplete(requestId: String) =
        submitted == ProjectSubmission(requestId, current())

    fun submit(requestId: String): ProjectConfigurationUpdate? {
        val expectedRevision = requireNotNull(revision)
        invalidField = null
        val identityValues = identity.validate() ?: return null
        val repo = TextPolicy.trim(repository.text.toString())
        val base = TextPolicy.trim(branch.text.toString())
        invalidField =
            when {
                repo.isEmpty() -> ProjectConfigurationField.Repository
                base.isEmpty() -> ProjectConfigurationField.Branch
                else -> null
            }
        if (invalidField != null) return null
        submitted = ProjectSubmission(requestId, current())
        return ProjectConfigurationUpdate(
            requestId,
            ProjectEditorValues(identityValues, repo, base, crossProjectLogs),
            expectedRevision,
        )
    }
}

class ProjectCreationState internal constructor(internal val server: String) {
    val identity = ProjectIdentityState()
    var logo by mutableStateOf<ProjectLogoPayload?>(null)
        internal set

    var logoLoading by mutableStateOf(false)
        internal set

    var logoError by mutableStateOf<String?>(null)
        internal set

    private var submitted: ProjectSubmission<CreationInput>? = null

    private data class CreationInput(
        val identity: ProjectIdentityValues,
        val logo: ProjectLogoPayload?,
    )

    private fun current() = CreationInput(identity.input(), logo)

    internal fun canComplete(requestId: String) =
        !logoLoading && submitted == ProjectSubmission(requestId, current())

    fun canContinue() = !logoLoading && identity.validate() != null

    fun removeLogo() {
        if (!logoLoading) logo = null
    }

    fun submit(requestId: String): ProjectConfigurationCreation? {
        val values = identity.validate() ?: return null
        if (logoLoading) return null
        submitted = ProjectSubmission(requestId, current())
        return ProjectConfigurationCreation(requestId, values, logo)
    }
}

/** Retained project drafts. Navigation, lifetimes and all I/O are supplied by the host. */
class ProjectConfiguration(private val scope: CoroutineScope) {
    private val editors = HashMap<String, ProjectEditorState>()
    var creation: ProjectCreationState? = null
        private set

    private var logoJob: Job? = null

    fun editor(key: String, project: ProjectConfigurationSnapshot): ProjectEditorState =
        editors.getOrPut(key) { ProjectEditorState(project) }.also { it.refreshLogAccess(project) }

    fun create(server: String): ProjectCreationState =
        creation?.takeIf { it.server == server }
            ?: ProjectCreationState(server).also {
                val old = creation
                creation = it
                logoJob?.cancel()
                old?.logoLoading = false
                logoJob = null
            }

    fun savedEditor(key: String, requestId: String) {
        if (editors[key]?.canComplete(requestId) == true) editors.remove(key)
    }

    fun created(server: String, requestId: String) {
        if (creation?.server == server && creation?.canComplete(requestId) == true) creation = null
    }

    fun importLogo(draft: ProjectCreationState, read: suspend () -> ProjectLogoPayload) {
        if (creation !== draft || draft.logoLoading || !scope.isActive) return
        draft.logoLoading = true
        draft.logoError = null
        logoJob =
            scope.launch {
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
                }
            }
    }
}
