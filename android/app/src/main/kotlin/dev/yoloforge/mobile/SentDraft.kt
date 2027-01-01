package dev.yoloforge.mobile

import org.json.JSONObject

/** Match delivered content without discarding edits made while it was in flight. */
internal object SentDraft {
    fun matches(
        draft: JSONObject?,
        content: JSONObject,
        attachments: JSONObject,
        vararg fields: String,
    ): Boolean {
        if (draft == null) return true
        for (field in fields) {
            if (field == "grill_me") {
                if (draft.optBoolean(field) != content.optBoolean(field)) return false
            } else if (value(draft, field) != value(content, field)) {
                return false
            }
        }
        for (field in listOf("images", "files")) {
            val saved =
                if (field == "images")
                    ClipboardImages.selected(draft.optJSONArray(field)).toString()
                else draft.optJSONArray(field)?.toString() ?: "[]"
            val sent = attachments.optJSONArray(field)?.toString() ?: "[]"
            if (saved != sent) return false
        }
        return true
    }

    private fun value(source: JSONObject, field: String): String =
        if (source.isNull(field)) "" else source.optString(field)
}
