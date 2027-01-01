package dev.yoloforge.mobile

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import org.json.JSONObject

internal class SnapshotEvents(
    api: Api,
    initialCursor: Long,
    changed: () -> Unit,
    statisticsChanged: (String) -> Unit = {},
    archiveChanged: (String, JSONObject) -> Unit = { _, _ -> },
    releaseChanged: (JSONObject) -> Unit = {},
    intentChanged: (JSONObject) -> Unit = {},
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : AutoCloseable {
    private val stream =
        SnapshotEventStream(
            initialCursor,
            changed,
            api::invalidateModelCatalog,
            statisticsChanged,
            { id, archive -> archiveChanged(id, JSONObject(archive)) },
            { releaseChanged(JSONObject(it)) },
            { intentChanged(JSONObject(it)) },
        )

    internal val listener = CoroutineScope(dispatcher).launch { stream.listen(api::events) }

    fun cursor(): Long = stream.cursor

    fun connected(): Boolean = stream.connected

    override fun close() = listener.cancel()
}
