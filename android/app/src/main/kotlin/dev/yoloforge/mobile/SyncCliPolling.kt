package dev.yoloforge.mobile

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay

/** Reads only the output endpoint. No sync commands or status reads belong to this loop. */
internal class SyncCliPolling(
    private val read: suspend (ULong) -> SyncCliBatch,
    private val receive: (SyncCliBatch) -> Unit,
    private val failed: (String) -> Unit,
    private val pause: suspend (Long) -> Unit = { delay(it) },
) {
    suspend fun run(initialCursor: ULong) {
        var cursor = initialCursor
        while (true) {
            try {
                val batch = read(cursor)
                require(batch.cursor >= cursor || batch.truncated) {
                    "Live-CLI-Cursor ist zurückgesprungen"
                }
                receive(batch)
                val progressed = batch.cursor != cursor
                cursor = batch.cursor
                // Long polling normally waits on the server; empty immediate replies must not spin.
                if (!progressed) pause(250)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                val reason =
                    when (failure) {
                        is Api.HttpFailure -> "HTTP ${failure.status}"
                        else -> failure.javaClass.simpleName
                    }
                failed("Live-CLI-Abruf fehlgeschlagen: $reason. Neuer Versuch in 3 s.")
                pause(3000)
            }
        }
    }
}
