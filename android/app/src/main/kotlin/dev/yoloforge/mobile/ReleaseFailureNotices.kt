package dev.yoloforge.mobile

import org.json.JSONObject

/** Foreground notifications, scoped to the signed-in Factory's durable event cursor. */
internal class ReleaseFailureNotices {
    private var base: String? = null
    private var boot: String? = null
    private var cursor = 0L

    fun observe(endpoint: String, snapshot: JSONObject, project: String?): List<JSONObject> {
        val next = snapshot.optLong("event_cursor", -1)
        if (next < 0) return emptyList()
        val nextBoot = snapshot.optString("boot_id")
        if (endpoint != base || nextBoot != boot && next < cursor) {
            base = endpoint
            boot = nextBoot
            cursor = next
            return emptyList()
        }
        if (next < cursor) return emptyList()
        val failures =
            IntentFlow.records(snapshot.optJSONArray("release_failures")).sortedBy {
                it.optLong("sequence")
            }
        val unseen = ArrayList<JSONObject>()
        var last = cursor
        for (event in failures) {
            val sequence = event.optLong("sequence")
            if (sequence > last && sequence <= next) {
                if (project != null && event.optString("project") == project) unseen.add(event)
                last = sequence
            }
        }
        boot = nextBoot
        cursor = next
        return unseen
    }
}
