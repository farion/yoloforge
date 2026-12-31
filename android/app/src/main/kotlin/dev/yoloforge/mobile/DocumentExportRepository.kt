package dev.yoloforge.mobile

import androidx.lifecycle.ViewModel
import java.io.BufferedWriter
import java.io.IOException
import java.io.OutputStream
import java.io.OutputStreamWriter
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow

internal class DocumentExportRepository(private val open: () -> OutputStream?) {
    fun write(write: (BufferedWriter) -> Unit) {
        val stream = open() ?: throw IOException("Missing output stream")
        BufferedWriter(OutputStreamWriter(stream, Charsets.UTF_8)).use(write)
    }
}

internal enum class DocumentExportResult {
    SAVED,
    FAILED,
    ARCHIVE_SAVED,
    ARCHIVE_FAILED,
}

internal data class DocumentExportCompletion(
    val result: DocumentExportResult,
    val error: String? = null,
)

/**
 * Volatile chooser state and one-shot results survive rotation; accepted writes survive its owner.
 */
internal class LogExportState(private val queue: SerialOperations) : ViewModel() {
    constructor() : this(FactoryOperations.mutations)

    var pending: ComponentLog.Export? = null
    private val completed = Channel<DocumentExportCompletion>(Channel.UNLIMITED)
    val results = completed.receiveAsFlow()
    private val startedArchives = HashSet<String>()

    fun save(repository: DocumentExportRepository, write: (BufferedWriter) -> Unit) {
        if (
            !queue.submit({
                completed.trySend(DocumentExportCompletion(DocumentExportResult.FAILED))
            }) {
                repository.write(write)
                completed.trySend(DocumentExportCompletion(DocumentExportResult.SAVED))
            }
        )
            completed.trySend(DocumentExportCompletion(DocumentExportResult.FAILED))
    }

    fun saveBinary(open: () -> OutputStream?, write: (OutputStream) -> Unit) {
        if (
            !queue.submit({
                completed.trySend(DocumentExportCompletion(DocumentExportResult.FAILED))
            }) {
                val stream = open() ?: throw IOException("Missing output stream")
                stream.use(write)
                completed.trySend(DocumentExportCompletion(DocumentExportResult.SAVED))
            }
        )
            completed.trySend(DocumentExportCompletion(DocumentExportResult.FAILED))
    }

    fun saveArchive(repository: ArchiveExportRepository) {
        synchronized(startedArchives) { if (!startedArchives.add(repository.requestId)) return }
        if (
            !queue.submit({ failure ->
                completed.trySend(
                    DocumentExportCompletion(DocumentExportResult.ARCHIVE_FAILED, failure.message)
                )
            }) {
                repository.write()
                completed.trySend(DocumentExportCompletion(DocumentExportResult.ARCHIVE_SAVED))
            }
        )
            completed.trySend(
                DocumentExportCompletion(
                    DocumentExportResult.ARCHIVE_FAILED,
                    "Export konnte nicht gestartet werden.",
                )
            )
    }
}
