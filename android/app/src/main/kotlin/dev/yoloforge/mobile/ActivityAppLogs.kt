package dev.yoloforge.mobile

import android.widget.Toast

/** Queue the initial read before appending new entries; disk I/O survives Activity recreation. */
internal fun MainActivity.installAppLogs() {
    val app = application as YoloApplication
    val store = app.appLogs
    val queue = FactoryOperations.logs
    val failed: (Throwable) -> Unit = { failure ->
        ui {
            appLogsLoading = false
            appLogFeedback(
                "App-Logs konnten nicht gespeichert oder gelesen werden (${failure.javaClass.simpleName})."
            )
        }
    }
    appLogsLoading = true
    componentLog = ComponentLog { entry ->
        if (!queue.submit(failed) { store.append(entry) }) failed(OperationNotStarted())
    }
    if (
        !queue.submit(failed) {
            val rows = app.loadAppLogs()
            ui {
                componentLog.restoreGui(rows)
                appLogsLoading = false
                logView?.show(componentLog, online, logLoading)
            }
        }
    )
        failed(OperationNotStarted())
}

internal fun MainActivity.attachAppLogs(editor: SessionEditor) {
    if (!editor.canAttach() || editor.loadingLogAttachment) return
    val app = application as YoloApplication
    val secrets = listOfNotNull(activeApiToken, signInAttempt?.secret)
    editor.loadingLogAttachment = true
    val failed: (Throwable) -> Unit = { failure ->
        ui {
            editor.loadingLogAttachment = false
            if (liveConversation?.editor === editor)
                appLogFeedback(
                    "App-Logs konnten nicht gelesen werden (${failure.javaClass.simpleName})."
                )
        }
    }
    if (
        !FactoryOperations.logs.submit(failed) {
            val bytes = AppLogAttachment.render(app.appLogs.load(), secrets)
            ui {
                editor.loadingLogAttachment = false
                if (liveConversation?.editor !== editor || !editor.container.isAttachedToWindow)
                    return@ui
                if (bytes == null) {
                    appLogFeedback("Keine App-Logs zum Anhängen vorhanden.")
                } else {
                    try {
                        editor.addFile(
                            PromptFiles.fromBytes(AppLogAttachment.NAME, bytes, editor.files)
                        )
                    } catch (failure: IllegalArgumentException) {
                        appLogFeedback(
                            failure.message ?: "App-Logs konnten nicht angehängt werden."
                        )
                    }
                }
            }
        }
    )
        failed(OperationNotStarted())
}

/** Reading an empty or broken log store must not write new messages into that store. */
private fun MainActivity.appLogFeedback(message: String) {
    Toast.makeText(this, message, Toast.LENGTH_LONG).show()
}
