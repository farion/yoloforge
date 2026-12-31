package dev.yoloforge.mobile

/** Queue the initial read before appending new entries; disk I/O survives Activity recreation. */
internal fun MainActivity.installAppLogs() {
    val app = application as YoloApplication
    val store = app.appLogs
    val queue = FactoryOperations.logs
    val failed: (Throwable) -> Unit = { failure ->
        ui {
            appLogsLoading = false
            // Do not feed a failed log write back into the logging queue.
            android.widget.Toast.makeText(
                    this,
                    "App-Logs konnten nicht gespeichert oder gelesen werden (${failure.javaClass.simpleName}).",
                    android.widget.Toast.LENGTH_LONG,
                )
                .show()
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
