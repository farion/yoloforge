package dev.yoloforge.mobile

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.launch

internal class ActivityDocuments(
    private val activity: ComponentActivity,
    private val host: Host,
    registry: ActivityResultRegistry = activity.activityResultRegistry,
) {
    interface Host {
        fun composing(): Boolean

        fun currentEditor(editor: SessionEditor): Boolean

        fun intentAttachment(uri: Uri)

        fun archiveExport(uri: Uri)

        fun cancelArchiveExport()

        fun feedback(message: String)

        fun error(message: String?)
    }

    var projectLogoPicker: ((Uri) -> Unit)? = null
    private var questionImagePicker: ((Uri) -> Unit)? = null
    private var attachmentPickerEditor: SessionEditor? = null
    private var pickedImage: Uri? = null
    private val exports = ViewModelProvider(activity)[LogExportState::class.java]
    private val attachments = DocumentAttachments(activity.contentResolver)

    init {
        activity.lifecycleScope.launch {
            activity.lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                exports.results.collect {
                    when (it.result) {
                        DocumentExportResult.SAVED -> feedback(R.string.component_log_export_saved)
                        DocumentExportResult.FAILED ->
                            feedback(R.string.component_log_export_failed)
                        DocumentExportResult.ARCHIVE_SAVED ->
                            host.feedback("Anhang gespeichert und SHA256 geprueft")
                        DocumentExportResult.ARCHIVE_FAILED ->
                            host.error(it.error ?: "Anhang konnte nicht gespeichert werden.")
                    }
                }
            }
        }
    }

    private val pickers =
        REQUESTS.associateWith { request ->
            activity.registerForActivityResult(
                ActivityResultContracts.StartActivityForResult(),
                registry,
            ) { received ->
                result(request, received.resultCode, received.data)
            }
        }

    fun launch(intent: Intent, request: Int) {
        requireNotNull(pickers[request]) { "Unknown document request: $request" }.launch(intent)
    }

    fun clearScreenTargets() {
        attachmentPickerEditor = null
        questionImagePicker = null
    }

    fun clearExport() {
        exports.pending = null
    }

    fun appendAttachment(
        uri: Uri,
        pictures: MutableList<org.json.JSONObject>,
        files: MutableList<org.json.JSONObject>,
    ) = attachments.append(uri, pictures, files)

    fun appendImage(uri: Uri, pictures: MutableList<org.json.JSONObject>) =
        attachments.appendImage(uri, pictures)

    fun takeIntentAttachment(): Uri? = pickedImage.also { pickedImage = null }

    fun pickQuestionImage(target: (Uri) -> Unit) {
        questionImagePicker = target
        launch(imagePicker(), QUESTION_IMAGE)
    }

    fun pickSkill(folder: Boolean) {
        val intent =
            if (folder) Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
            else
                Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .setType("*/*")
                    .addCategory(Intent.CATEGORY_OPENABLE)
        launch(intent, if (folder) SKILL_DIRECTORY else SKILL_FILE)
    }

    fun pickSessionAttachment(editor: SessionEditor) {
        if (!editor.canAttach()) return
        attachmentPickerEditor = editor
        launch(
            Intent(Intent.ACTION_OPEN_DOCUMENT)
                .setType("*/*")
                .addCategory(Intent.CATEGORY_OPENABLE),
            SESSION_ATTACHMENT,
        )
    }

    fun chooseLogExport(log: ComponentLog) {
        if (exports.pending != null) return
        LogExportDialog(activity) { anonymize ->
                val export = log.export(anonymize)
                exports.pending = export
                try {
                    launch(
                        Intent(Intent.ACTION_CREATE_DOCUMENT)
                            .addCategory(Intent.CATEGORY_OPENABLE)
                            .setType("text/plain")
                            .putExtra(Intent.EXTRA_TITLE, export.fileName()),
                        LOG_EXPORT,
                    )
                } catch (_: ActivityNotFoundException) {
                    exports.pending = null
                    feedback(R.string.component_log_export_picker_missing)
                }
            }
            .show()
    }

    private fun result(request: Int, code: Int, data: Intent?) {
        val uri = data?.data?.takeIf { code == Activity.RESULT_OK }
        when (request) {
            SKILL_FILE,
            SKILL_DIRECTORY -> {
                val model = ViewModelProvider(activity)[AdministrationViewModel::class.java]
                if (uri != null)
                    model.importSkill(activity.applicationContext, uri, request == SKILL_DIRECTORY)
                else model.pendingSkillImport = null
            }
            PROJECT_LOGO -> {
                val target = projectLogoPicker
                projectLogoPicker = null
                if (uri != null) target?.invoke(uri)
            }
            LOG_EXPORT -> {
                val export = exports.pending
                exports.pending = null
                if (uri != null) {
                    if (export != null) saveLogExport(export, uri)
                    else feedback(R.string.component_log_export_retry)
                }
            }
            QUESTION_IMAGE -> {
                val target = questionImagePicker
                questionImagePicker = null
                if (uri != null) target?.invoke(uri)
            }
            ARCHIVE_EXPORT -> {
                if (uri != null) host.archiveExport(uri)
                else
                    try {
                        host.cancelArchiveExport()
                    } catch (failure: Exception) {
                        host.error(failure.message)
                    }
            }
            SESSION_ATTACHMENT -> {
                val editor = attachmentPickerEditor
                attachmentPickerEditor = null
                if (
                    uri != null &&
                        editor != null &&
                        host.currentEditor(editor) &&
                        editor.canAttach()
                ) {
                    try {
                        attachments.append(uri, editor.images, editor.files)
                        editor.update()
                        editor.persist()
                        editor.requestFocus()
                    } catch (_: Exception) {
                        host.feedback("Datei konnte nicht angehängt werden.")
                    }
                }
            }
            INTENT_ATTACHMENT ->
                if (uri != null) {
                    if (host.composing()) host.intentAttachment(uri) else pickedImage = uri
                }
        }
    }

    private fun saveLogExport(export: ComponentLog.Export, uri: Uri) {
        val resolver = activity.applicationContext.contentResolver
        exports.save(
            DocumentExportRepository { resolver.openOutputStream(uri, "wt") },
            export::writeTo,
        )
    }

    private fun feedback(resource: Int) {
        host.feedback(activity.getString(resource))
    }

    companion object {
        const val INTENT_ATTACHMENT = 11
        const val ARCHIVE_EXPORT = 12
        const val SESSION_ATTACHMENT = 14
        const val QUESTION_IMAGE = 15
        const val PROJECT_LOGO = 16
        const val LOG_EXPORT = 17
        const val SKILL_FILE = 18
        const val SKILL_DIRECTORY = 19
        private val REQUESTS =
            listOf(
                INTENT_ATTACHMENT,
                ARCHIVE_EXPORT,
                SESSION_ATTACHMENT,
                QUESTION_IMAGE,
                PROJECT_LOGO,
                LOG_EXPORT,
                SKILL_FILE,
                SKILL_DIRECTORY,
            )

        private fun imagePicker() =
            Intent(Intent.ACTION_OPEN_DOCUMENT)
                .setType("image/*")
                .addCategory(Intent.CATEGORY_OPENABLE)
    }
}
