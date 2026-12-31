package dev.yoloforge.mobile

import android.text.format.DateFormat
import android.util.Log
import android.view.View
import android.widget.TextView
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import java.util.Date
import org.json.JSONObject

internal fun MainActivity.older(before: Long, load: (Long) -> Unit) {
    if (before == 0L) return
    val target = page
    val more = ConversationActionView(this)
    val title = "Ältere Einträge laden"
    more.show(
        title,
        null,
        action = {
            more.show(title, "Ältere Einträge werden gerade geladen.", action = {})
            target.removeView(more)
            load(before)
        },
    )
    addControl(target, more, true)
}

internal fun MainActivity.loadPage(endpoint: String, name: String?, ready: (JSONObject) -> Unit) {
    val started = generation
    contentLoading("Daten für „" + name + "“ werden gerade geladen.")
    navigationRead {
        try {
            val result = api().request("GET", endpoint, null)
            ui {
                if (generation == started) {
                    loading(false)
                    ready(result)
                }
            }
        } catch (failure: Exception) {
            Log.w("YoloForge", "Factory data read failed: " + failure.javaClass.getSimpleName())
            ui {
                if (generation == started) {
                    loading(false)
                    toast(name + " konnten nicht geladen werden.")
                }
            }
        }
    }
}

internal fun MainActivity.date(epoch: Long): String {
    return if (epoch <= 0) ""
    else
        (DateFormat.getDateFormat(this).format(Date(epoch)) +
            " " +
            DateFormat.getTimeFormat(this).format(Date(epoch)))
}

internal fun MainActivity.bindIntentTitle(
    view: TextView,
    ticket: JSONObject,
    reference: Boolean,
    accessibleCard: View? = null,
) {
    val key = if (reference) ticketReference(ticket) else ""
    val text = (if (key.isEmpty()) "" else key + " · ") + IntentText.title(ticket)
    view.setText(text)
    view.setTooltipText(text)
    if (accessibleCard != null) accessibleCard.setContentDescription(text)
}

internal fun MainActivity.bindIntentTitle(
    view: HeaderTitleView,
    ticket: JSONObject,
    reference: Boolean,
) {
    val key = if (reference) ticketReference(ticket) else ""
    view.show((if (key.isEmpty()) "" else "$key · ") + IntentText.title(ticket))
}
