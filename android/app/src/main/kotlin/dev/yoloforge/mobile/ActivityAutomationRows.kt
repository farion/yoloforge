package dev.yoloforge.mobile

import android.widget.LinearLayout
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.ProjectAutomation.TimelineEntry
import dev.yoloforge.mobile.PromptDelivery.target

internal class ActivityAutomationRows(
    internal val owner: MainActivity,
    val entries: MutableList<TimelineEntry>,
    val target: LinearLayout,
    val expanded: MutableSet<String>,
    val project: String?,
    val compact: Boolean = false,
) {
    var next: Int = 0

    fun remaining(): Boolean {
        with(this@ActivityAutomationRows.owner) {
            with(this@ActivityAutomationRows) {
                return next < entries.size
            }
        }
    }

    fun before(
        message: ConversationHistory.Message,
        previous: OpenCodeTranscript?,
    ): OpenCodeTranscript? {
        with(this@ActivityAutomationRows.owner) {
            with(this@ActivityAutomationRows) {
                var previous = previous
                while (
                    remaining() && entries.get(next).time < ProjectAutomation.messageTime(message)
                ) {
                    if (previous != null) {
                        previous.finish(false)
                        previous = null
                    }
                    append(entries.get(next++))
                }
                return previous
            }
        }
    }

    fun rest() {
        with(this@ActivityAutomationRows.owner) {
            with(this@ActivityAutomationRows) { while (remaining()) append(entries.get(next++)) }
        }
    }

    fun append(entry: TimelineEntry) {
        with(this@ActivityAutomationRows.owner) {
            with(this@ActivityAutomationRows) {
                val row = entry.value
                when (entry.kind) {
                    "git_operations" -> {
                        val title =
                            (if (compact) "" else "Factory · ") +
                                IntegrationPresentation.gitTitle(row) +
                                " · " +
                                IntegrationPresentation.gitStatus(row)
                        automationBlock(
                            target,
                            "git/" + row.optLong("sequence"),
                            title,
                            IntegrationPresentation.gitDetails(row),
                            if (row.optInt("exit_code", -1) == 0 && !row.optBoolean("spawn_failed"))
                                FactoryStyle.GREEN
                            else FactoryStyle.RED,
                            expanded,
                            true,
                            { loadGitLog(project, row.optLong("sequence"), title) },
                            compact,
                        )
                    }

                    "validations" -> {
                        val title =
                            (if (compact) "" else "Factory · ") +
                                "Integrationsvalidierung #" +
                                row.optLong("integration") +
                                " · " +
                                ProjectAutomation.status(row.optString("state"))
                        collectionContent(target, listOf(title)) {
                            FactoryTimelineActionScreen(
                                title,
                                "running" == row.optString("state"),
                                compact,
                                ProjectAutomation.color(row.optString("state")),
                            ) {
                                openValidation(row)
                            }
                        }
                    }

                    "history" -> {
                        val title =
                            "Factory · " +
                                ProjectRelease.title(row) +
                                " · " +
                                ProjectRelease.status(row)
                        collectionContent(target, listOf(title)) {
                            FactoryTimelineActionScreen(
                                title,
                                "running" == row.optString("status"),
                            ) {
                                showReleaseOutput(project, row.optString("id"), row)
                            }
                        }
                    }

                    "native_script" ->
                        button(
                            target,
                            "OpenCode · $ " +
                                ProjectAutomation.scriptCaption(row) +
                                " · " +
                                ProjectAutomation.nativeScriptStatus(row),
                            { openNativeScript(entry) },
                            ProjectAutomation.toolRunning(row),
                        )

                    "validation_handoff" -> {
                        val text =
                            "#" +
                                row.optLong("integration") +
                                " · " +
                                (if (compact) "Fehlgeschlagene Validierung reparieren"
                                else ProjectAutomation.handoff("validation_failed"))
                        collectionContent(target, listOf(text)) {
                            FactoryTimelineScreen(
                                text,
                                true,
                                text,
                                { openValidation(row) },
                                compact,
                            )
                        }
                    }

                    "handoffs" -> {
                        val text = ProjectAutomation.handoff(row.optString("reason"))
                        val release = IntentFlow.field(row, "release")
                        val label =
                            if (row.isNull("integration")) text
                            else "#" + row.optLong("integration") + " · " + text
                        val open: (() -> Unit)? =
                            if (
                                "release_failed" == row.optString("reason") && release.isNotEmpty()
                            ) {
                                { showReleaseOutput(project, release, null) }
                            } else null
                        collectionContent(target, listOf(label)) {
                            FactoryTimelineScreen(
                                label,
                                true,
                                "Zugehöriges Release-Log öffnen",
                                open,
                            )
                        }
                    }

                    "integration_events" -> {
                        val step = row.optString("step")
                        val details: MutableList<String> =
                            ArrayList<String>(
                                listOf<String>(
                                    "#" +
                                        row.optLong("integration") +
                                        " · " +
                                        row.optString("commit")
                                )
                            )
                        for (key in mutableListOf<String>("branch", "directory", "blocker")) {
                            val value = IntentFlow.field(row, key)
                            if (!value.isEmpty()) details.add(value)
                        }
                        val title =
                            when (step) {
                                "handoff" ->
                                    if (compact)
                                        "Integrator · Merge-Kandidat zur Validierung übergeben"
                                    else
                                        "Integrator → Factory · Merge-Kandidat zur Validierung übergeben"
                                "conflict" ->
                                    if (compact) "Integrator · Git-Konflikt auflösen"
                                    else "Factory → Integrator · Git-Konflikt auflösen"
                                "factory_merged" ->
                                    (if (compact) "" else "Factory · ") +
                                        "Geprüften Commit übernommen"
                                "target_confirmed" ->
                                    (if (compact) "" else "Factory · ") + "Im Zielbranch bestätigt"
                                "target_blocked" ->
                                    (if (compact) "" else "Factory · ") +
                                        "Übernahme in den Zielbranch blockiert"
                                else -> step
                            }
                        automationBlock(
                            target,
                            "integration/" + row.optLong("sequence"),
                            title,
                            java.lang.String.join("\n", details),
                            if (ProjectAutomation.stepFailed(entry)) FactoryStyle.RED
                            else FactoryStyle.PETROL,
                            expanded,
                            deterministic = compact,
                        )
                    }

                    "intent_step" -> {
                        val message = ProjectAutomation.intentIntegrationStep(row)
                        val run = IntentFlow.field(row, "validation_log_run")
                        val git = row.optLong("git_log_sequence", 0)
                        val title = date(entry.time) + " · " + message
                        val preview =
                            if (git == 0L) ProjectAutomation.intentLog(row, message)
                            else if (row.isNull("log")) getString(R.string.git_output_not_recorded)
                            else if (row.optString("log").isEmpty())
                                getString(R.string.git_output_empty)
                            else row.optString("log")
                        automationBlock(
                            target,
                            "intent-integration/" + entry.key,
                            title,
                            preview!!,
                            FactoryStyle.PURPLE,
                            expanded,
                            false,
                            if (git != 0L)
                                fun() {
                                    loadGitLog(project, git, title)
                                }
                            else if (run.isEmpty()) null
                            else
                                fun() {
                                    loadValidationLog(project, run)
                                },
                        )
                    }

                    "intent_log" -> intentLogRow(target, row, expanded)
                }
            }
        }
    }
}
