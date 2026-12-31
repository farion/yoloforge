package dev.yoloforge.mobile

import dev.yoloforge.mobile.ProjectAutomationPresentation.validationTitle
import kotlin.math.min
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** Presentation of server-owned automation facts; never infers success from prose. */
internal object ProjectAutomation {
    const val MERGER_CAPABILITY: String = "factory-owned-merger-v1"

    /** First read is a snapshot, not a new event (also after process restart). */
    fun newCleanupError(previous: String?, error: String): Boolean {
        return previous != null && !error.isEmpty() && (error != previous)
    }

    fun mergerPrompt(path: String): Boolean {
        return path.matches("/v1/projects/[^/]+/merger/prompt".toRegex())
    }

    fun mergerRetry(path: String): Boolean {
        return path.matches("/v1/projects/[^/]+/merger/retry".toRegex())
    }

    fun blocker(code: String): String = ProjectAutomationPresentation.blocker(code)

    fun stepDone(entry: TimelineEntry): Boolean {
        return "validations" != entry.kind || !entry.value.isNull("finished_ms")
    }

    fun stepFailed(entry: TimelineEntry): Boolean {
        return when (entry.kind) {
            "validations" ->
                ProjectAutomationHistory.validationFailed(entry.value.optString("state"))

            "git_operations" ->
                entry.value.optBoolean("spawn_failed") || entry.value.optInt("exit_code", -1) != 0

            "integration_events" ->
                entry.value.optString("step") in setOf("conflict", "target_blocked")

            else -> false
        }
    }

    fun engineerTimeline(view: JSONObject): MutableList<TimelineEntry> =
        ProjectAutomationHistory.engineer(
            buildList {
                addFactoryRows(view, "handoffs")
                addFactoryRows(view, "history")
            }
        )

    fun timeline(view: JSONObject): MutableList<TimelineEntry> =
        ProjectAutomationHistory.merger(
            buildList {
                for (kind in
                    listOf(
                        "git_operations",
                        "validations",
                        "integration_events",
                        "handoffs",
                        "history",
                    )) addFactoryRows(view, kind)
            }
        )

    private fun MutableList<TimelineEntry>.addFactoryRows(view: JSONObject, kind: String) {
        for (value in IntentFlow.records(view.optJSONArray(kind))) {
            val time =
                when (kind) {
                    "integration_events",
                    "handoffs" -> value.optLong("at_ms")
                    "history" -> value.optLong("started_unix_ms")
                    "validations" -> value.optLong("queued_ms", value.optLong("started_ms"))
                    else -> value.optLong("started_ms")
                }
            add(TimelineEntry(kind, value, time))
            if (
                "validations" == kind &&
                    !value.isNull("finished_ms") &&
                    ProjectAutomationHistory.validationHandsOff(
                        value.optString("state"),
                        value.optString("next_action"),
                    )
            )
                add(TimelineEntry("validation_handoff", value, value.optLong("finished_ms")))
        }
    }

    fun intentTimeline(
        integration: JSONObject?,
        log: MutableCollection<JSONObject>,
    ): MutableList<TimelineEntry> {
        val entries: MutableList<TimelineEntry> = ArrayList<TimelineEntry>()
        if (integration != null) {
            val steps: MutableList<JSONObject> =
                IntentFlow.records(integration.optJSONArray("steps"))
            for (i in steps.indices) {
                val step = steps.get(i)
                entries.add(
                    TimelineEntry(
                        "intent_step",
                        step,
                        step.optLong("at_ms"),
                        IntentFlow.field(IntentFlow.child(integration, "progress"), "integration") +
                            "/" +
                            i +
                            "/" +
                            step.optLong("at_ms"),
                    )
                )
            }
        }
        for (entry in log) entries.add(
            TimelineEntry("intent_log", entry, entry.optLong("created_unix_ms"))
        )
        ProjectAutomationHistory.sort(entries)
        return entries
    }

    fun withNativeScripts(
        factory: List<TimelineEntry>,
        rows: List<ConversationHistory.Message>,
    ): MutableList<TimelineEntry> {
        val entries: MutableList<TimelineEntry> = ArrayList<TimelineEntry>(factory)
        for (row in rows) {
            if ("assistant" != row.value.optString("type", row.value.optString("role"))) continue
            val parts = TranscriptNativeProjection.nativeParts(row.value)
            if (parts == null) continue
            for (i in 0..<parts.length()) {
                val part = parts.optJSONObject(i) ?: continue
                if (scriptCommand(part).isEmpty()) continue
                val time = timestamp(IntentFlow.child(part, "state"), "start", messageTime(row))
                entries.add(
                    TimelineEntry(
                        "native_script",
                        part,
                        time,
                        row.value.optString("id", row.source + "/" + row.position) + "/" + i,
                    )
                )
            }
        }
        ProjectAutomationHistory.sort(entries)
        return entries
    }

    fun scriptCommand(tool: JSONObject?): String {
        if (
            tool == null ||
                !ProjectAutomationScripts.isShellTool(
                    tool.optString("type"),
                    tool.optString("tool", tool.optString("name")),
                )
        )
            return ""
        val state = tool.optJSONObject("state")
        val input = state?.opt("input")?.takeUnless { it === JSONObject.NULL } ?: tool.opt("input")
        val command =
            when (input) {
                is JSONObject -> IntentFlow.field(input, "command")
                is String -> input
                else -> ""
            }
        return ProjectAutomationScripts.command(
            command,
            toolStatus(tool),
            timestamp(state, "start", -1) >= 0,
        )
    }

    fun toolStatus(tool: JSONObject): String {
        val state = tool.optJSONObject("state")
        return TranscriptNativeProjection.string(state, "status").takeIf {
            TextPolicy.trim(it).isNotEmpty()
        }
            ?: TranscriptNativeProjection.string(tool, "status").takeIf {
                TextPolicy.trim(it).isNotEmpty()
            }
            ?: ""
    }

    fun toolRunning(tool: JSONObject): Boolean = ProjectAutomationScripts.running(toolStatus(tool))

    fun nativeScriptStatus(tool: JSONObject): String =
        ProjectAutomationPresentation.nativeScriptStatus(toolStatus(tool))

    fun scriptCaption(tool: JSONObject?): String =
        ProjectAutomationScripts.caption(scriptCommand(tool))

    fun messageTime(message: ConversationHistory.Message): Long {
        val value = message.value
        return timestamp(
            value,
            "created",
            timestamp(value.optJSONObject("info"), "created", message.capturedMs),
        )
    }

    private fun timestamp(value: JSONObject?, field: String, fallback: Long): Long =
        value?.optJSONObject("time")?.optLong(field, fallback) ?: fallback

    fun ownedMessages(
        view: JSONObject,
        messages: List<ConversationHistory.Message>,
    ): List<ConversationHistory.Message> {
        val commands =
            IntentFlow.records(view.optJSONArray("tasks"))
                .flatMap { task ->
                    val ids = task.optJSONArray("commands")
                    if (ids == null) emptyList() else (0 until ids.length()).map(ids::optString)
                }
                .toSet()
        return messages.filter { it.source in commands }
    }

    fun handoff(reason: String): String = ProjectAutomationPresentation.handoff(reason)

    fun status(state: String): String = ProjectAutomationPresentation.status(state)

    fun action(action: String): String = ProjectAutomationPresentation.action(action)

    fun color(state: String): Int = ProjectAutomationPresentation.color(state)

    fun details(run: JSONObject): String =
        ProjectAutomationPresentation.validationDetails(
            commit = run.optString("commit"),
            runner = IntentFlow.field(run, "runner"),
            elapsedMs =
                if (run.isNull("finished_ms")) null
                else run.optLong("finished_ms") - run.optLong("started_ms"),
            exitCode = if (run.isNull("exit_code")) null else run.optInt("exit_code"),
            nextAction = run.optString("next_action"),
            log = run.optString("log"),
        )

    fun validationToOpen(view: JSONObject, integration: Long): JSONObject? {
        val runs = orderedValidations(view.optJSONArray("validations"))
        for (i in runs.indices.reversed()) {
            val run = runs.get(i)
            if (run.optLong("integration", -1) == integration) return run
        }
        return null
    }

    fun flatSteps(tasks: List<Task>): MutableList<TimelineEntry> =
        tasks
            .flatMap { it.steps.entries }
            .distinctBy { it.key }
            .map { it.value }
            .toMutableList()
            .also(ProjectAutomationHistory::sort)

    fun intentIntegrationCommand(state: String?, submission: Boolean): String {
        return (if (submission)
            when (state) {
                "pending" -> "Übergabe des geprüften Stands eingereiht"
                "accepted" -> "Geprüfter Stand wird an die Factory übergeben"
                "succeeded" -> "Übergabe des geprüften Stands abgeschlossen"
                "failed" -> "Übergabe des geprüften Stands fehlgeschlagen"
                else -> state
            }
        else
            when (state) {
                "pending" -> "Integrator-Agent eingereiht"
                "accepted" -> "Integrator-Agent läuft"
                "succeeded" -> "Integrator-Agent hat seinen Lauf abgeschlossen"
                "failed" -> "Integrator-Agent fehlgeschlagen"
                else -> state
            })!!
    }

    fun intentIntegrationStep(step: JSONObject): String? {
        val state = step.optString("state")
        return when (step.optString("kind")) {
            "git" ->
                "Git " +
                    step.optString("operation") +
                    " · " +
                    (if (step.optBoolean("spawn_failed")) "Git konnte nicht gestartet werden."
                    else if (step.isNull("exit_code")) "Durch Signal beendet"
                    else if (step.optInt("exit_code") == 0) "Erfolgreich"
                    else "Fehlgeschlagen (Exit " + step.optInt("exit_code") + ")")

            "conflict" -> "Git-Konflikt erkannt"
            "agent" -> intentIntegrationCommand(state, false)
            "candidate" -> "Integrator hat die Reparatur zur Validierung übergeben"
            "validation" -> "Integrationsvalidierung · " + status(state)

            "integrated" -> "Im Factory-Stand übernommen"
            else -> step.toString()
        }
    }

    fun intentIntegrationResult(intentState: String, integration: JSONObject?): Int {
        // Only the Intent state can say that acceptance was opened.
        val progress: JSONObject? = IntentFlow.child(integration, "progress")
        return when (intentState) {
            "target_main_confirmed" -> R.string.integration_result_handed_to_acceptance
            "waiting_acceptance" -> R.string.intent_result_handed_to_acceptance
            "accepted" -> R.string.integration_result_accepted
            "cancelled" -> R.string.integration_result_cancelled
            else ->
                if (
                    "integrated" == IntentFlow.field(progress, "status") &&
                        IntentFlow.field(progress, "blocker").isEmpty()
                )
                    R.string.integration_result_integrated
                else 0
        }
    }

    fun intentLog(row: JSONObject?, fallback: String?): String? {
        val log: String = IntentFlow.field(row, "log")
        if (!TextPolicy.blank(log)) return log
        val commit: String = IntentFlow.field(row, "commit")
        return if (commit.isEmpty()) fallback else commit
    }

    fun intentIntegrationStatus(integration: JSONObject): String {
        val progress = integration.optJSONObject("progress")
        if (progress == null) return ""
        val steps: MutableList<JSONObject> = IntentFlow.records(integration.optJSONArray("steps"))
        val blocked: String = IntentFlow.field(progress, "blocker")
        if (!blocked.isEmpty()) return blocker(blocked)
        if ("conflict" == progress.optString("status"))
            for (i in steps.indices.reversed()) {
                val step = steps.get(i)
                if ("validation" != step.optString("kind")) continue
                if (
                    ProjectAutomationHistory.validationFailed(step.optString("state")) &&
                        IntentFlow.field(step, "commit") == IntentFlow.field(progress, "commit")
                )
                    return if (progress.optBoolean("working"))
                        "Integrator repariert die fehlgeschlagene Validierung"
                    else "Wartet auf den Integrator"
                break
            }
        return IntegrationPresentation.integrationStatus(progress)
    }

    fun orderedValidations(values: JSONArray?): MutableList<JSONObject> {
        val rows: MutableList<JSONObject> = ArrayList<JSONObject>()
        if (values != null)
            for (i in 0..<values.length()) if (values.optJSONObject(i) != null)
                rows.add(values.optJSONObject(i))
        rows.sortBy { it.optLong("started_ms") }
        return rows
    }

    internal class TimelineEntry(
        override val kind: String,
        val value: JSONObject,
        override val time: Long,
        val key: String = "",
    ) : AutomationHistoryRow {
        override val sequence =
            when (kind) {
                "git_operations",
                "integration_events",
                "handoffs",
                "intent_log" -> value.optLong("sequence")
                "validations",
                "validation_handoff" -> value.optLong("integration")
                else -> 0L
            }
        override val identity = if (kind == "native_script") key else value.optString("id")
        override val integration =
            value.optLong("integration").takeUnless { value.isNull("integration") }
        override val release =
            if (kind == "handoffs")
                ProjectAutomationHistory.releaseHandoff(
                    value.optString("reason"),
                    IntentFlow.field(value, "release").ifEmpty { null },
                )
            else null
    }

    internal class Task(val key: String) {
        var metadata: JSONObject? = null
        val steps: MutableMap<String, TimelineEntry> = LinkedHashMap<String, TimelineEntry>()
        val messages: MutableMap<String, ConversationHistory.Message> =
            LinkedHashMap<String, ConversationHistory.Message>()

        fun agentMessages(): Map<String, List<ConversationHistory.Message>> =
            messages.values
                .groupBy { it.source }
                .mapValues { (_, rows) -> ConversationHistory.orderedWindow(listOf(rows)) }

        fun orderedMessages(): List<ConversationHistory.Message> = agentMessages().values.flatten()

        fun complete(): Boolean {
            return metadata != null &&
                "integrated" == IntentFlow.child(metadata, "progress")!!.optString("status")
        }

        fun title(): String {
            if (metadata == null) {
                for (step in steps.values) if ("validations" == step.kind)
                    return validationTitle("", step.value.optLong("integration"))
                if (!steps.isEmpty() && "git_operations" == steps.values.iterator().next().kind)
                    return "Sync durchführen"
                if (key.startsWith("integration/"))
                    return "Integration #" + key.substring(12) + " verarbeiten"
                return "Integrator-Auftrag"
            }
            val title: String = IntentFlow.field(metadata, "title")
            val source = metadata!!.optString("source")
            var name: String = IntentFlow.field(metadata, "source_name")
            if (name.isEmpty()) name = source.substring(source.indexOf('/') + 1)
            val intentKey: String = IntentFlow.field(metadata, "intent_key")
            val validation: String =
                IntentFlow.child(metadata, "progress")!!.optString("validation_state")
            if ("queued" == validation || "running" == validation)
                return validationTitle(intentKey, metadata!!.optLong("integration"))
            if (source.startsWith("release/"))
                return "Release-Ergebnis integrieren · #" + metadata!!.optLong("integration")
            if (!title.isEmpty() || !intentKey.isEmpty())
                return (if (intentKey.isEmpty()) "Intent" else intentKey) +
                    " „" +
                    title +
                    "“ integrieren"
            if (
                source.startsWith("desktop/") ||
                    source.startsWith("personal/") ||
                    source.startsWith("merger/")
            )
                return (if (
                    "conflict" == IntentFlow.child(metadata, "progress")!!.optString("status")
                )
                    "Sync reparieren"
                else "Sync durchführen") + " · " + name + " · #" + metadata!!.optLong("integration")
            return "Intents integrieren"
        }

        fun current(): String {
            if (metadata == null) return ""
            val progress: JSONObject? = IntentFlow.child(metadata, "progress")
            val code: String = IntentFlow.field(progress, "blocker")
            if (!code.isEmpty()) return blocker(code)
            if (repairing())
                return if (progress!!.optBoolean("working")) "Validierungsfehler beheben"
                else "Wartet auf den Integrator"
            val status = IntegrationPresentation.integrationStatus(progress!!)
            val commit: String = IntentFlow.field(progress, "commit")
            return if (complete()) commit.substring(0, min(12, commit.length)) else status
        }

        fun repairing(): Boolean {
            return metadata != null &&
                "conflict" == IntentFlow.child(metadata, "progress")!!.optString("status") &&
                steps.values
                    .asSequence()
                    .filter { it.kind == "validations" }
                    .maxByOrNull { it.time }
                    ?.let(::stepFailed) == true
        }

        fun waiting(): Boolean {
            return metadata != null &&
                !complete() &&
                IntentFlow.field(IntentFlow.child(metadata, "progress"), "blocker").isEmpty() &&
                !IntentFlow.child(metadata, "progress")!!.optBoolean("working")
        }
    }

    /** Insertion-ordered presentation cache. Updates replace facts, never parent rows. */
    internal class TaskList {
        val tasks: MutableMap<String, Task> = LinkedHashMap<String, Task>()
        val commands: MutableMap<String, String> = LinkedHashMap<String, String>()
        var clearedThrough: Long = 0

        fun update(
            view: JSONObject,
            entries: List<TimelineEntry>,
            messages: List<ConversationHistory.Message>,
        ): MutableList<Task> {
            val cleared = view.optLong("cleared_through_ms")
            if (cleared < clearedThrough) return ArrayList<Task>(tasks.values)
            if (cleared > clearedThrough) {
                tasks.clear()
                commands.clear()
                clearedThrough = cleared
            }
            val metadataRows: MutableList<JSONObject> =
                IntentFlow.records(view.optJSONArray("tasks"))
            for (metadata in metadataRows) {
                val key = "integration/" + metadata.optLong("integration")
                val ids = metadata.optJSONArray("commands")
                if (ids != null) for (i in 0..<ids.length()) commands.put(ids.optString(i), key)
            }
            reassignCommands()
            for (metadata in metadataRows) {
                val key = "integration/" + metadata.optLong("integration")
                tasks.getOrPut(key) { Task(key) }.metadata = metadata
            }
            // Older servers still provide their current integration, but no job ownership.
            val progress = IntegrationPresentation.integrationProgress(view)
            if (
                progress != null &&
                    metadataRows.none { metadata ->
                        metadata.optLong("integration") == progress.optLong("integration")
                    }
            ) {
                try {
                    val metadata =
                        JSONObject()
                            .put("integration", progress.optLong("integration"))
                            .put("progress", progress)
                    tasks
                        .computeIfAbsent("integration/" + progress.optLong("integration")) { key ->
                            Task(key)
                        }
                        .metadata = metadata
                } catch (impossible: JSONException) {
                    throw IllegalStateException(impossible)
                }
            }
            for (entry in entries) {
                val step =
                    "${entry.kind}/${entry.value.optString("id", entry.value.optString("sequence", entry.key))}"
                val key =
                    ProjectAutomationHistory.taskKey(
                        entry.kind,
                        step,
                        entry.integration,
                        entry.value.optLong("batch").takeUnless { entry.value.isNull("batch") },
                    )
                tasks.getOrPut(key) { Task(key) }.steps[step] = entry
            }
            for (message in messages) {
                val key = commands.getOrDefault(message.source, "command/" + message.source)
                val id =
                    message.source +
                        "/" +
                        message.value.optString("id", message.sequence.toString())
                tasks.getOrPut(key) { Task(key) }.messages[id] = message
            }
            return ArrayList<Task>(tasks.values)
        }

        private fun reassignCommands() {
            if (tasks.keys.none { owner(it) != it }) return
            val owned =
                tasks.values
                    .groupBy { owner(it.key) }
                    .mapValues { (key, previous) ->
                        val task = tasks[key] ?: Task(key)
                        if (previous.size != 1 || previous.single() !== task) {
                            // Temporary command tasks contain only messages. Keep the parent and
                            // source order.
                            val messages = buildMap { previous.forEach { putAll(it.messages) } }
                            task.messages.clear()
                            task.messages.putAll(messages)
                        }
                        task
                    }
            tasks.clear()
            tasks.putAll(owned)
        }

        private fun owner(key: String): String =
            if (key.startsWith("command/")) commands[key.removePrefix("command/")] ?: key else key
    }
}
