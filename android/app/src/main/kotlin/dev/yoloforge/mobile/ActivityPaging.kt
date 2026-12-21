package dev.yoloforge.mobile

import android.text.format.DateFormat
import android.util.Log
import android.view.View
import android.widget.TextView
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.Companion.intentTitle
import dev.yoloforge.mobile.MainActivity.Work
import dev.yoloforge.mobile.ProjectUsage.read
import java.util.Date
import java.util.function.Consumer
import java.util.function.LongConsumer
import org.json.JSONObject

internal fun MainActivity.older(before: Long, load: LongConsumer) {
    if (before == 0L) return
    val target = page
    val more = ConversationActionView(this)
    val title = "Ältere Einträge laden"
    more.show(title, null, Runnable {
        more.show(title, "Ältere Einträge werden gerade geladen.", Runnable {})
        target.removeView(more)
        load.accept(before)
    })
    addControl(target, more, true)
}

internal fun MainActivity.loadPage(endpoint: String, name: String?, ready: Consumer<JSONObject>) {
    val started = generation
    contentLoading("Daten für „" + name + "“ werden gerade geladen.")
    navigationRead(MainActivity.Work {
        try {
            val result = api().request("GET", endpoint, null)
            ui(Runnable ui@{
                if (generation == started) {
                    loading(false)
                    ready.accept(result)
                }
            })
        } catch (failure: Exception) {
            Log.w("YoloForge", "Factory data read failed: " + failure.javaClass.getSimpleName())
            ui(Runnable ui@{
                if (generation == started) {
                    loading(false)
                    toast(name + " konnten nicht geladen werden.")
                }
            })
        }
    })
}

internal fun MainActivity.date(epoch: Long): String {
    return if (epoch <= 0) "" else (DateFormat.getDateFormat(this).format(Date(epoch)) + " " +
            DateFormat.getTimeFormat(this).format(Date(epoch)))
}

internal fun MainActivity.bindIntentTitle(
    view: TextView,
    ticket: JSONObject,
    reference: Boolean,
    accessibleCard: View? = null
) {
    val key = if (reference) ticketReference(ticket) else ""
    val text = (if (key.isEmpty()) "" else key + " · ") + intentTitle(ticket)
    view.setText(text)
    view.setTooltipText(text)
    if (accessibleCard != null) accessibleCard.setContentDescription(text)
}

internal fun MainActivity.bindIntentTitle(view: HeaderTitleView, ticket: JSONObject, reference: Boolean) {
    val key = if (reference) ticketReference(ticket) else ""
    view.show((if (key.isEmpty()) "" else "$key · ") + intentTitle(ticket))
}
