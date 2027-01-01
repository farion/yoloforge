package dev.yoloforge.mobile

import android.content.Context
import org.json.JSONObject

internal fun Context.intentTooltipDependencies(flow: IntentFlow, ticket: JSONObject): String {
    val ids = ticket.optJSONArray("depends_on")
    val rows =
        (0 until (ids?.length() ?: 0)).map { index ->
            val id = ids!!.getString(index)
            val row = flow.find("tickets", id)
            if (row == null) id
            else
                listOf(
                        row.optString("key"),
                        IntentText.title(row),
                        IntentFlow.state(row)
                            .label(resources.configuration.locales[0].language == "de"),
                    )
                    .filter { it.isNotBlank() }
                    .joinToString(" · ")
        }
    return getString(R.string.intent_tooltip_dependencies) +
        ": " +
        rows.joinToString(", ").ifEmpty { getString(R.string.intent_tooltip_no_dependencies) }
}
