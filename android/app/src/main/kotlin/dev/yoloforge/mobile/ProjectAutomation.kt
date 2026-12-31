package dev.yoloforge.mobile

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

    fun blocker(code: String): String {
        return when (code) {
            "" -> ""
            "server_upgrade" -> "Factory und App für den Integrator gemeinsam aktualisieren."
            "workspace_failed" -> "Der Integrator-Arbeitsbereich konnte nicht vorbereitet werden."
            "prompt_unconfirmed" ->
                "Der Prompt ist bisher weder im OpenCode-Verlauf noch in der Inbox sichtbar."
            "legacy_takeover_required",
            "worker_missing" ->
                "Die Factory wartet auf die Übernahme des bestehenden Integrators. Arbeitsstand und Verlauf bleiben erhalten."
            "model_missing" ->
                "Integrator-Modell oder Zugang nicht bereit. Prüfe Default-Modelle und Provider in den Desktop-Settings."
            "factory_state" -> "Prüfe zuerst den Factory-Stand unter Synchronisierung."
            "paused" -> "Projekt pausiert. Setze die Verarbeitung im Projektmenü fort."
            "busy" ->
                "Der Integrator wartet auf seinen Arbeitsbereich oder einen freien Merge-Slot."
            "agent_failed" ->
                "Die Factory setzt die Konfliktlösung nach einer kurzen Wartezeit automatisch fort. Arbeitsstand und Verlauf bleiben erhalten."
            "execution_idle" -> "OpenCode ist inaktiv. Die Factory wartet auf das Turn-Ergebnis."
            "opencode_unavailable" ->
                "Die Factory erreicht OpenCode nicht. Ein automatischer Wiederholungsversuch folgt."
            "archive_failed" ->
                "Der Integrator-Verlauf konnte nicht gespeichert werden. Prüfe Factory-Speicher und Log."
            "git_failed" ->
                "Git-Integration fehlgeschlagen. Prüfe Factory-Log und Git-Speicher. Ein automatischer Wiederholungsversuch folgt."
            "validation_failed" -> "Validierung fehlgeschlagen"
            else -> "Integrator meldet: " + code
        }
    }

    private fun validationTitle(intentKey: String, integration: Long): String {
        return if (intentKey.isEmpty()) "Integration #" + integration + " validieren"
        else intentKey + " für die Integration validieren"
    }

    fun stepDone(entry: TimelineEntry): Boolean {
        return "validations" != entry.kind || !entry.value.isNull("finished_ms")
    }

    fun stepFailed(entry: TimelineEntry): Boolean {
        return when (entry.kind) {
            "validations" ->
                mutableListOf<String>("failed", "script_error")
                    .contains(entry.value.optString("state"))

            "git_operations" ->
                entry.value.optBoolean("spawn_failed") || entry.value.optInt("exit_code", -1) != 0

            "integration_events" ->
                mutableListOf<String>("conflict", "target_blocked")
                    .contains(entry.value.optString("step"))

            else -> false
        }
    }

    fun engineerTimeline(view: JSONObject): MutableList<TimelineEntry> {
        val entries = timeline(view)
        entries.removeIf { entry: TimelineEntry? ->
            when (entry!!.kind) {
                "handoffs" -> !engineerHandoff(entry.value)
                "history" ->
                    IntentFlow.records(view.optJSONArray("handoffs")).stream().noneMatch {
                        handoff: JSONObject? ->
                        ProjectAutomation.engineerHandoff(handoff!!) &&
                            entry.value.optString("id") == handoff.optString("release")
                    }

                else -> true
            }
        }
        return entries
    }

    private fun engineerHandoff(handoff: JSONObject): Boolean {
        return "engineer_release" == handoff.optString("reason") &&
            !handoff.isNull("release") &&
            handoff.isNull("integration")
    }

    fun timeline(view: JSONObject): MutableList<TimelineEntry> {
        val entries: MutableList<TimelineEntry> = ArrayList<TimelineEntry>()
        for (kind in
            arrayOf<String>(
                "git_operations",
                "validations",
                "integration_events",
                "handoffs",
                "history",
            )) {
            val values = view.optJSONArray(kind)
            if (values == null) continue
            for (i in 0..<values.length()) {
                val value = values.optJSONObject(i)
                if (value == null) continue
                if (
                    "history" == kind &&
                        entries.stream().noneMatch { entry: TimelineEntry? ->
                            "handoffs" == entry!!.kind &&
                                "engineer_release" == entry.value.optString("reason") &&
                                value.optString("id") == entry.value.optString("release")
                        }
                )
                    continue
                var time =
                    value.optLong(
                        when (kind) {
                            "integration_events",
                            "handoffs" -> "at_ms"
                            "history" -> "started_unix_ms"
                            else -> "started_ms"
                        }
                    )
                if ("validations" == kind) time = value.optLong("queued_ms", time)
                entries.add(TimelineEntry(kind, value, time))
                if (
                    "validations" == kind &&
                        mutableListOf<String>("failed", "script_error")
                            .contains(value.optString("state")) &&
                        !value.isNull("finished_ms") &&
                        mutableListOf<String>(
                                "repair_product",
                                "repair_scripts",
                                "repair_integration",
                            )
                            .contains(value.optString("next_action"))
                )
                    entries.add(
                        TimelineEntry("validation_handoff", value, value.optLong("finished_ms"))
                    )
            }
        }
        sort(entries)
        return entries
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
        sort(entries)
        return entries
    }

    private fun sort(entries: MutableList<TimelineEntry>) {
        entries.sortWith(
            compareBy<TimelineEntry> { it.time }
                .thenBy { entry ->
                    when (entry.kind) {
                        "handoffs",
                        "intent_log" -> 1
                        "validation_handoff" -> 3
                        else -> 2
                    }
                }
                .thenBy { entry ->
                    when (entry.kind) {
                        "git_operations",
                        "integration_events",
                        "handoffs",
                        "intent_log" -> entry.value.optLong("sequence")

                        "validations",
                        "validation_handoff" -> entry.value.optLong("integration")
                        else -> 0
                    }
                }
                .thenBy { entry ->
                    when (entry.kind) {
                        "git_operations" -> 0
                        "integration_events" -> 1
                        "validations" -> 3
                        "validation_handoff" -> 4
                        "handoffs" -> 5
                        "history" -> 6
                        else -> 7
                    }
                }
                .thenBy { entry ->
                    if ("native_script" == entry.kind) entry.key else entry.value.optString("id")
                }
        )
    }

    fun withNativeScripts(
        factory: MutableList<TimelineEntry>,
        rows: List<ConversationHistory.Message>,
    ): MutableList<TimelineEntry> {
        val entries: MutableList<TimelineEntry> = ArrayList<TimelineEntry>(factory)
        for (row in rows) {
            if ("assistant" != row.value.optString("type", row.value.optString("role"))) continue
            val parts = TranscriptNativeProjection.nativeParts(row.value)
            if (parts == null) continue
            for (i in 0..<parts.length()) {
                val part = parts.optJSONObject(i)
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
        sort(entries)
        return entries
    }

    fun scriptCommand(tool: JSONObject?): String {
        if (
            tool == null ||
                !mutableListOf<String>(
                        "tool",
                        "tool-call",
                        "tool_call",
                        "tool-result",
                        "tool_result",
                    )
                    .contains(tool.optString("type")) ||
                !mutableListOf<String>("bash", "shell")
                    .contains(tool.optString("tool", tool.optString("name")))
        )
            return ""
        val state = tool.optJSONObject("state")
        val status = toolStatus(tool)
        if ("pending" == status && timestamp(state, "start", -1) < 0) return ""
        var input = if (state == null) null else state.opt("input")
        if (input == null || input === JSONObject.NULL) input = tool.opt("input")
        val command =
            if (input is JSONObject) IntentFlow.field(input, "command")
            else if (input is String) input else ""
        for (segment in
            command.split("[;|&\n]".toRegex()).dropLastWhile { it.isEmpty() }.toTypedArray()) {
            val words =
                segment
                    .trim { it <= ' ' }
                    .split("\\s+".toRegex())
                    .dropLastWhile { it.isEmpty() }
                    .toTypedArray()
            var executable = unquote(words[0])
            if (mutableListOf<String>("bash", "sh", "/bin/bash", "/bin/sh").contains(executable)) {
                executable = ""
                for (i in 1..<words.size) if (!words[i].startsWith("-")) {
                    executable = unquote(words[i])
                    break
                }
            }
            if (
                mutableListOf<String>(
                        ".factory/validate.sh",
                        "./.factory/validate.sh",
                        ".factory/release.sh",
                        "./.factory/release.sh",
                    )
                    .contains(executable)
            )
                return command
        }
        return ""
    }

    private fun unquote(word: String): String {
        return word.replace("^[\"']+|[\"']+$".toRegex(), "")
    }

    fun toolStatus(tool: JSONObject): String {
        val details = tool.optJSONObject("state")
        if (
            details != null &&
                details.opt("status") is String &&
                !details.getString("status").trim { it <= ' ' }.isEmpty()
        )
            return details.getString("status")
        return if (
            tool.opt("status") is String && !tool.getString("status").trim { it <= ' ' }.isEmpty()
        )
            tool.getString("status")
        else ""
    }

    fun toolRunning(tool: JSONObject): Boolean {
        val status = toolStatus(tool)
        return "running" == status || "streaming" == status
    }

    fun nativeScriptStatus(tool: JSONObject): String {
        val state = toolStatus(tool)
        return when (state) {
            "running",
            "streaming" -> status("running")
            "pending" -> "Noch nicht gestartet"
            "completed",
            "success" -> status("succeeded")
            "failed",
            "error" -> status("failed")
            else -> state
        }
    }

    fun scriptCaption(tool: JSONObject?): String {
        val command = scriptCommand(tool)
        val first = command.split("\\r\\n|\\r|\\n".toRegex(), limit = 2).toTypedArray()[0]
        if (first.length > 100) return first.substring(0, 100) + "…"
        return if (command == first) first else first + "…"
    }

    fun messageTime(message: ConversationHistory.Message): Long {
        val value = message.value
        return timestamp(
            value,
            "created",
            timestamp(value.optJSONObject("info"), "created", message.capturedMs),
        )
    }

    private fun timestamp(value: JSONObject?, field: String?, fallback: Long): Long {
        val time = if (value == null) null else value.optJSONObject("time")
        return if (time == null) fallback else time.optLong(field, fallback)
    }

    fun chronological(
        messages: List<ConversationHistory.Message>
    ): List<ConversationHistory.Message> {
        return messages.sortedWith(
            compareBy<ConversationHistory.Message> { messageTime(it) }
                .thenBy { it.source }
                .thenBy { it.sequence }
        )
    }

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

    fun handoff(reason: String): String {
        return when (reason) {
            "release_failed" -> "Factory → Integrator: Fehlgeschlagenes Release untersuchen."
            "engineer_release" -> "Projekt-Engineer → Factory: Release-Skript ausführen."
            "script_changes" ->
                "Projekt-Engineer → Factory: Skriptänderungen integrieren und validieren."
            "script_conflict" ->
                "Project Engineer → Integrator: Konflikt beim Integrieren der Skriptänderungen auflösen."
            "validation_retry" ->
                "Projekt-Engineer → Factory: Validierung nach der Diagnose erneut ausführen."
            "product_repair" -> "Factory → Integrator: Fehlgeschlagene Validierung reparieren."
            "validation_failed" -> "Factory → Integrator: Fehlgeschlagene Validierung reparieren."
            else -> reason
        }
    }

    fun status(state: String): String {
        return when (state) {
            "queued" -> "Wartet auf Runner"
            "running" -> "In Ausführung"
            "succeeded" -> "Erfolgreich"
            "interrupted" -> "Wird erneut ausgeführt"
            "failed",
            "script_error" -> "Fehlgeschlagen"
            else -> state
        }
    }

    fun action(action: String): String {
        return when (action) {
            "waiting_runner" -> "Wartet auf geeigneten Projekt-Runner"
            "running" -> "Validierung läuft"
            "validated" -> "Validierung erfolgreich"
            "rechecked" -> "Durch neueren Validierungslauf ersetzt"
            "repair_product" -> "Integrator repariert die fehlgeschlagene Validierung"
            "repair_integration" -> "Integrator integriert die Skriptreparatur"
            "repair_scripts" -> "Integrator repariert die fehlgeschlagene Validierung"
            "runner_reconnect" ->
                "Runner-Verbindung unterbrochen; Validierung wird erneut ausgeführt"
            "validation_failed" -> "Validierung fehlgeschlagen"
            "diagnosing" -> "Wartet auf den Integrator"
            else -> action
        }
    }

    fun color(state: String): Int {
        return when (state) {
            "succeeded" -> FactoryStyle.GREEN
            "failed",
            "script_error" -> FactoryStyle.RED
            "running" -> FactoryStyle.BLUE
            else -> FactoryStyle.AMBER
        }
    }

    fun details(run: JSONObject): String {
        return "$ bash .factory/validate.sh\nCommit: " +
            run.optString("commit") +
            "\nRunner: " +
            IntentFlow.field(run, "runner") +
            "\n" +
            (if (run.isNull("finished_ms")) "Laufend oder wartend"
            else (run.optLong("finished_ms") - run.optLong("started_ms")).toString() + " ms") +
            " · Exit: " +
            (if (run.isNull("exit_code")) "—" else run.optInt("exit_code")) +
            "\n" +
            action(run.optString("next_action")) +
            "\n\n" +
            run.optString("log")
    }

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
            .also { sort(it) }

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
            "validation" ->
                "Integrationsvalidierung · " +
                    when (state) {
                        "queued" -> "Wartet auf Runner"
                        "running" -> "In Ausführung"
                        "succeeded" -> "Erfolgreich"
                        "interrupted" -> "Wird erneut ausgeführt"
                        "failed",
                        "script_error" -> "Fehlgeschlagen"
                        else -> state
                    }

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
                    mutableListOf<String>("failed", "script_error")
                        .contains(step.optString("state")) &&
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
        val kind: String,
        val value: JSONObject,
        val time: Long,
        val key: String = "",
    )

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
            val owned: MutableMap<String, Task> = LinkedHashMap<String, Task>()
            for (previous in tasks.values) {
                val key =
                    if (previous.key.startsWith("command/"))
                        commands.getOrDefault(previous.key.substring(8), previous.key)
                    else previous.key
                val task = owned.computeIfAbsent(key) { key -> Task(key) }
                if (previous.metadata != null) task.metadata = previous.metadata
                task.steps.putAll(previous.steps)
                task.messages.putAll(previous.messages)
            }
            tasks.clear()
            tasks.putAll(owned)
            for (metadata in metadataRows) tasks
                .computeIfAbsent("integration/" + metadata.optLong("integration")) { key ->
                    Task(key)
                }
                .metadata = metadata
            // Older servers still provide their current integration, but no job ownership.
            val progress = IntegrationPresentation.integrationProgress(view)
            if (
                progress != null &&
                    metadataRows.stream().noneMatch { m: JSONObject? ->
                        m!!.optLong("integration") == progress.optLong("integration")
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
                    entry.kind +
                        "/" +
                        entry.value.optString("id", entry.value.optString("sequence", entry.key))
                val key =
                    if (!entry.value.isNull("integration"))
                        "integration/" + entry.value.optLong("integration")
                    else if ("git_operations" == entry.kind)
                        (if (!entry.value.isNull("batch"))
                            "git-batch/" + entry.value.optLong("batch")
                        else "sync/legacy")
                    else "step/" + step
                tasks.computeIfAbsent(key) { key -> Task(key) }.steps.put(step, entry)
            }
            for (message in messages) {
                val key = commands.getOrDefault(message.source, "command/" + message.source)
                val id =
                    message.source +
                        "/" +
                        message.value.optString("id", message.sequence.toString())
                tasks.computeIfAbsent(key) { key -> Task(key) }.messages.put(id, message)
            }
            return ArrayList<Task>(tasks.values)
        }
    }
}
