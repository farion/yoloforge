package dev.yoloforge.mobile

import java.net.HttpURLConnection
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/** disconnect() can wait on an I/O lock; cleanup must outlive a cancelled reader, not its UI. */
internal object HttpCleanup {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    fun disconnect(connection: HttpURLConnection) {
        scope.launch { connection.disconnect() }
    }
}
