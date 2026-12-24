package dev.yoloforge.mobile

import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import java.util.function.Predicate
import org.json.JSONArray
import org.json.JSONObject

/** Shared controls: the chronological document must not replace their behavior. */
internal data class IntentConversationSupport(val recovery: IntentRecovery?, val blockerDetail: String)

internal fun ActivityConversation.intentSupport(intent: JSONObject): IntentConversationSupport =
    with(owner) {
        val flow = IntentFlow(snapshot)
        val recovery = IntentRecovery.resolve(flow, intent, online, Predicate { flow.problemOpen(it) })
        var detail = ""
        if (IntentFlow.intentHasBlocker(intent) && recovery?.problem()?.optString("reason").isNullOrBlank()) {
            detail = flow.intentBlockerDetail(intent)
            if (detail.isEmpty() && IntentFlow.state(intent) != IntentState.RecoveryQueued &&
                flow.intentClarifications(intent).isEmpty() && !loadingIntentContext) {
                detail = getString(R.string.intent_blocked_without_error_details)
            }
        }
        IntentConversationSupport(recovery, detail)
    }

internal fun ActivityConversation.renderIntentSupport(target: LinearLayout, intent: JSONObject) {
    val support = intentSupport(intent)
    with(owner) {
        if (support.blockerDetail.isNotEmpty()) intentIntegrationLabel(target, support.blockerDetail, FactoryStyle.RED)
        support.recovery?.let { renderIntentRecovery(target, it, intent) }
    }
}

internal fun MainActivity.renderIntentSettings(
    target: LinearLayout, intent: JSONObject, settings: JSONObject?, unavailable: Boolean, mcps: JSONArray?,
) {
    intentIntegrationLabel(target, "Settings", FactoryStyle.TEXT)
    intentDetailBlankLine(target)
    intentIntegrationLabel(target, "Runner: " + intentRunnerLabel(IntentFlow.field(intent, "requested_runner")), FactoryStyle.MUTED)
    if (settings != null) {
        val models = IntentFlow.child(settings, "models")
        val override = intentModel(IntentFlow.child(models, "implementer_override"), "access_id")
        val resolved = intentModel(IntentFlow.child(models, "implementer"), "access_id")
        intentIntegrationLabel(target, "Modell: " + (if (override.isNotEmpty()) override else if (resolved.isEmpty()) "Default" else "Default ($resolved)"), FactoryStyle.MUTED)
        intentDetailToggle(target, "Grill me", settings.optBoolean("grill_me"))
        intentDetailToggle(target, "Projektwissen", settings.optBoolean("include_project_knowledge"))
        val names = DirectOptions.mcpNames(settings.optJSONArray("local_mcps"), mcps)
        intentIntegrationLabel(target, "MCPs: " + if (names.isEmpty()) "Keine" else names.joinToString(", "), FactoryStyle.MUTED)
    } else {
        intentIntegrationLabel(target,
            if (unavailable) getString(R.string.intent_settings_update_factory) else if (online) "Settings werden geladen …" else "Offline",
            FactoryStyle.MUTED)
    }
}
