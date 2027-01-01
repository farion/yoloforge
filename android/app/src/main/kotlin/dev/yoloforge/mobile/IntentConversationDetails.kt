package dev.yoloforge.mobile

import android.widget.LinearLayout
import org.json.JSONArray
import org.json.JSONObject

/** Shared controls: the chronological document must not replace their behavior. */
internal data class IntentConversationSupport(
    val recovery: IntentRecovery?,
    val blockerDetail: String,
)

internal fun ActivityConversation.intentSupport(intent: JSONObject): IntentConversationSupport =
    with(owner) {
        val flow = intentFlow()
        val recovery = IntentRecovery.resolve(flow, intent, online, { flow.problemOpen(it) })
        var detail = ""
        if (
            IntentFlow.intentHasBlocker(intent) &&
                recovery?.problem?.optString("reason").isNullOrBlank()
        ) {
            detail = flow.intentBlockerDetail(intent)
            if (
                detail.isEmpty() &&
                    IntentFlow.state(intent) != IntentState.RecoveryQueued &&
                    flow.intentClarifications(intent).isEmpty() &&
                    !loadingIntentContext
            ) {
                detail = getString(R.string.intent_blocked_without_error_details)
            }
        }
        IntentConversationSupport(recovery, detail)
    }

internal fun ActivityConversation.renderIntentSupport(
    target: LinearLayout,
    intent: JSONObject,
    support: IntentConversationSupport = intentSupport(intent),
) {
    with(owner) {
        if (support.blockerDetail.isNotEmpty()) {
            val runner = infrastructureObservations.connections.intent(intentFlow(), intent)
            collectionContent(target, listOf(support.blockerDetail)) {
                TranscriptDetailText(support.blockerDetail, runner.color(FactoryStyle.RED))
            }
        }
        support.recovery?.let { renderIntentRecovery(target, it, intent) }
    }
}

internal fun MainActivity.renderIntentSettings(
    target: LinearLayout,
    intent: JSONObject,
    settings: JSONObject?,
    unavailable: Boolean,
    mcps: JSONArray?,
) {
    intentIntegrationLabel(target, "Settings", FactoryStyle.TEXT)
    intentDetailBlankLine(target)
    val runner = infrastructureObservations.connections.intent(intentFlow(), intent)
    val assignment = intentRunnerLabel(IntentFlow.field(intent, "requested_runner"))
    collectionContent(target, listOf("Runner: $assignment")) {
        TranscriptDetailText(runner.assignment(assignment), FactoryStyle.MUTED)
    }
    if (settings != null) {
        if ((settings.optJSONArray("dependencies")?.length() ?: 0) > 0) {
            intentIntegrationLabel(target, "Abhängigkeiten", FactoryStyle.TEXT)
        }
        for (row in records(settings.optJSONArray("dependencies"))) {
            val state =
                if (row.optBoolean("integrated")) "Integriert"
                else IntentFlow.state(row).label(true)
            val label = "${row.optString("key")} · ${row.optString("title")} · $state"
            collectionContent(target, listOf(label)) {
                androidx.compose.material3.TextButton(
                    onClick = {
                        val id = row.getString("id")
                        openIntentCard(find("tickets", id) ?: row)
                    }
                ) {
                    androidx.compose.material3.Text(label)
                }
            }
        }
        val models = IntentFlow.child(settings, "models")
        val override = intentModel(IntentFlow.child(models, "implementer_override"), "access_id")
        val resolved = intentModel(IntentFlow.child(models, "implementer"), "access_id")
        intentIntegrationLabel(
            target,
            "Modell: " +
                (if (override.isNotEmpty()) override
                else if (resolved.isEmpty()) "Default" else "Default ($resolved)"),
            FactoryStyle.MUTED,
        )
        intentDetailToggle(target, "Grill me", settings.optBoolean("grill_me"))
        intentDetailToggle(
            target,
            "Projektwissen",
            settings.optBoolean("include_project_knowledge"),
        )
        val names = DirectOptions.mcpNames(settings.optJSONArray("local_mcps"), mcps)
        intentIntegrationLabel(
            target,
            "MCPs: " + if (names.isEmpty()) "Keine" else names.joinToString(", "),
            FactoryStyle.MUTED,
        )
    } else {
        intentIntegrationLabel(
            target,
            if (unavailable) getString(R.string.intent_settings_update_factory)
            else if (online) "Settings werden geladen …" else "Offline",
            FactoryStyle.MUTED,
        )
    }
}
