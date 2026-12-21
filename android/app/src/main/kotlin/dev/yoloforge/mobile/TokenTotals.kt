package dev.yoloforge.mobile

import java.math.BigInteger
import java.util.Locale
import org.json.JSONObject

/** Both list pills and Overview tooltips read the server's deduplicated totals. */
internal object TokenTotals {
    @JvmStatic
    fun label(snapshot: JSONObject?, group: String, id: String?): String {
        val totals = IntentFlow.child(IntentFlow.child(snapshot, "token_totals"), group)
        if (totals == null || id == null || !totals.has(id) || totals.isNull(id)) return ""
        return try {
            val tokens = BigInteger(totals.get(id).toString())
            if (tokens.signum() >= 0) String.format(Locale.GERMANY, "%,d Tks", tokens) else ""
        } catch (_: Exception) {
            ""
        }
    }

    @JvmStatic
    fun intent(snapshot: JSONObject?, ticket: JSONObject?): String =
        label(snapshot, "by_intent", IntentFlow.field(ticket, "id"))

    @JvmStatic
    fun intentTooltip(snapshot: JSONObject?, ticket: JSONObject?, status: String): String {
        val tokens = intent(snapshot, ticket)
        return status + if (tokens.isEmpty()) "" else "\n$tokens"
    }
}
