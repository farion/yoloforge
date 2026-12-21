package dev.yoloforge.mobile

import java.util.function.Consumer
import org.json.JSONArray
import org.json.JSONObject

/** Compatibility projection from unchanged server JSON to existing screen snapshots. */
internal object ApiViews {
    fun snapshot(api: Api, query: JSONObject, models: ModelCatalog, diagnostic: Consumer<String>?): JSONObject {
        val response = ApiViewPages.read(query) { page -> api.request("POST", Api.VIEW_PATH, page) }
        val snapshot = response.getJSONObject("snapshot")
        val projects = snapshot.optJSONArray("projects")
        if (projects != null) {
            for (i in 0 until projects.length()) projects.getJSONObject(i).put("_metadata", true)
        }
        val rows = response.optJSONArray("rows")
        if (rows != null && rows.length() > 0) {
            val tickets = JSONArray()
            for (i in 0 until rows.length()) {
                val ticket = JSONObject(rows.getJSONObject(i).toString())
                ticket.put("description", ticket.optString("preview"))
                if (ticket.optBoolean("has_prompt")) ticket.put("prompt", ticket.optString("preview"))
                ticket.put("_metadata", true)
                tickets.put(ticket)
            }
            snapshot.put("tickets", tickets)
        }
        for ((target, source) in listOf(
            "_page" to "next", "_sequence" to "next_sequence", "_counts" to "counts",
            "_activity_counts" to "activity_counts", "_direct_counts" to "direct_counts",
            "_navigation" to "navigation",
        )) snapshot.put(target, response.opt(source))
        val picker = response.optJSONObject("project_picker")
        snapshot.put("_project_picker", picker)
        if (projects != null) {
            api.attachPickerArtwork(projects, picker) { id -> api.request("GET", "/v1/projects/$id", null) }
        }
        snapshot.put("_runner_offline", response.optBoolean("runner_offline"))
        snapshot.put("_query", JSONObject(query.toString()))
        val questions = snapshot.optJSONArray("questions")
        if (questions != null) {
            for (i in 0 until questions.length()) questions.getJSONObject(i).put("_metadata", true)
        }
        IntentFlow.validate(snapshot)
        models.attach(snapshot, { api.optionalObject("/v1/model-settings") }, diagnostic)
        return snapshot
    }
}
