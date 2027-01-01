package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

internal fun JSONObject.shallowCopy(): JSONObject =
    JSONObject(this, keys().asSequence().toList().toTypedArray())

/** One loaded API view: list metadata is not a full intent or part of snapshot context. */
internal class ApiView(val response: JSONObject, query: JSONObject) {
    val query = query.shallowCopy()
    val snapshot: JSONObject
        get() = response.getJSONObject("snapshot")

    // Loaded only by the existing explicit detail read, never synthesized from rows.
    var fullIntent: JSONObject? = null
        set(value) {
            val row =
                value?.let { detail ->
                    IntentFlow.records(rows).firstOrNull {
                        it.optString("id") == detail.optString("id") &&
                            it.optLong("revision") == detail.optLong("revision")
                    }
                }
            if (row?.has("keep_active") == true)
                value.put("keep_active", row.getBoolean("keep_active"))
            field = value
        }

    val rows: JSONArray?
        get() = response.optJSONArray("rows")

    val navigation: JSONObject?
        get() = response.optJSONObject("navigation")

    val projectPicker: JSONObject?
        get() = response.optJSONObject("project_picker")

    val next: JSONObject?
        get() = response.optJSONObject("next")

    val nextSequence: Long?
        get() = if (response.isNull("next_sequence")) null else response.getLong("next_sequence")

    fun flow() = IntentFlow(snapshot, this)

    fun retainNewerIntents(previous: ApiView) {
        if (snapshot.opt("boot_id") != previous.snapshot.opt("boot_id")) return
        val known = IntentFlow.records(previous.rows).associateBy { it.optString("id") }
        for (row in IntentFlow.records(rows)) {
            val newer = known[row.optString("id")] ?: continue
            if (newer.optLong("revision") > row.optLong("revision")) observeIntent(newer)
        }
    }

    /** A context refresh supplies another native IntentRow, not a reconstructed ticket. */
    fun observeIntent(row: JSONObject) {
        val entries = rows ?: return
        val id = row.optString("id")
        val detail = fullIntent
        if (detail?.optString("id") == id && detail.optLong("revision") > row.optLong("revision"))
            return
        for (i in 0 until entries.length()) {
            val current = entries.getJSONObject(i)
            if (current.optString("id") != id) continue
            if (current.optLong("revision") > row.optLong("revision")) return
            entries.put(i, row)
            if (
                fullIntent?.optString("id") == id &&
                    requireNotNull(fullIntent).optLong("revision") < row.optLong("revision")
            )
                fullIntent = null
            return
        }
    }

    fun intents(): MutableList<JSONObject> {
        val entries = IntentFlow.records(rows)
        val detail = fullIntent ?: return entries
        val index = entries.indexOfFirst { it.optString("id") == detail.optString("id") }
        if (index >= 0) entries[index] = detail else entries.add(detail)
        return entries
    }

    fun removeIntent(id: String) {
        if (fullIntent?.optString("id") == id) fullIntent = null
        for (entries in listOfNotNull(rows, snapshot.optJSONArray("tickets"))) {
            for (index in entries.length() - 1 downTo 0) {
                if (entries.optJSONObject(index)?.optString("id") == id) entries.remove(index)
            }
        }
    }

    fun validate() {
        IntentFlow.validate(snapshot)
        rows?.let { values ->
            for (i in 0 until values.length()) IntentFlow.state(values.getJSONObject(i))
        }
    }
}
