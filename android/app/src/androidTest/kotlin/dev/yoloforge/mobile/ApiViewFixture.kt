package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Reuse existing domain fixtures while explicitly installing a loaded API view. */
internal fun MainActivity.installViewFixture(
    context: JSONObject,
    query: JSONObject = JSONObject(),
) {
    setView(
        ApiView(
            JSONObject()
                .put("snapshot", context)
                .put("rows", context.optJSONArray("tickets") ?: JSONArray()),
            query,
        )
    )
}
