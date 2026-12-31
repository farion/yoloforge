package dev.yoloforge.mobile

import android.content.Context
import java.util.StringJoiner
import org.json.JSONArray
import org.json.JSONObject

/** Mobile projection of the Factory snapshot used by Overview, Intents and OpenCode. */
internal class IntentFlow(snapshot: JSONObject?, internal val view: ApiView? = null) {
    internal val snapshot: JSONObject
    internal val indexes: MutableMap<String, MutableMap<String, JSONObject>?> =
        HashMap<String, MutableMap<String, JSONObject>?>()

    init {
        this.snapshot = if (snapshot == null) JSONObject() else snapshot
    }

    internal enum class MilestoneStatus(val color: Int, val label: Int) {
        INPUT(FactoryStyle.PURPLE, R.string.milestone_input),
        COMPLETE(FactoryStyle.GREEN, R.string.milestone_complete),
        NOT_NEEDED(FactoryStyle.GREEN, R.string.milestone_not_needed),
        WORKING(FactoryStyle.BLUE, R.string.milestone_working),
        OPEN(-0x7f7f80, R.string.milestone_open),
    }

    internal class IncompatibleServer :
        IllegalArgumentException(
            "Factory und Android-App aktualisieren: typisierte Intent-Zustände (" +
                IntentState.CAPABILITY +
                ") erforderlich."
        )

    fun list(key: String?): MutableList<JSONObject> {
        if (key == "tickets" && view != null) return view.intents()
        return records(snapshot.optJSONArray(key))
    }

    fun find(table: String?, id: String): JSONObject? {
        if (id.isEmpty()) return null
        return indexes
            .computeIfAbsent(table!!) { key: String? ->
                val result: kotlin.collections.MutableMap<String, JSONObject> =
                    LinkedHashMap<String, JSONObject>()
                for (value in list(key)) result.put(value.optString("id"), value)
                result
            }!!
            .get(id)
    }

    fun supports(capability: String?): Boolean {
        return contains(snapshot.optJSONArray("server_capabilities"), capability!!)
    }

    fun integrationTimeline(ticket: JSONObject?): JSONObject? {
        val context = snapshot.optJSONObject("_intent_context")
        return if (context != null && field(ticket, "id") == field(child(context, "intent"), "id"))
            child(child(context, "integration"), "timeline")
        else null
    }

    internal data class RunChoice(val run: JSONObject, val label: String) {
        fun matches(selected: JSONObject?): Boolean {
            return if (sessionStage(run) && sessionStage(selected))
                discussion(run) == discussion(selected) && root(run) == root(selected)
            else if (reviewerStage(run) && reviewerStage(selected)) (root(run) == root(selected))
            else (field(run, "id") == field(selected, "id"))
        }

        fun selectedLabel(): String? {
            return if (sessionStage(run) || mergerStage(run)) label else runRole(run)
        }
    }

    internal enum class RunPhase(val label: String) {
        ORCHESTRATOR("Orchestrator"),
        IMPLEMENTER("Implementer"),
        REVIEW("Review"),
        MERGER("Integrator");

        fun primary(run: JSONObject?): Boolean {
            return when (this) {
                ORCHESTRATOR -> ("Orchestrator" == runRole(run))
                IMPLEMENTER -> "Implementer" == runRole(run) && !discussion(run)
                REVIEW -> reviewerStage(run)
                MERGER -> false
            }
        }

        companion object {
            fun of(run: JSONObject?): RunPhase {
                if (orchestratorRole(role(run))) return ORCHESTRATOR
                return when (runRole(run)) {
                    "Reviewer",
                    "Supervisor" -> REVIEW
                    "Git Merge",
                    "Integrator" -> MERGER
                    else -> IMPLEMENTER
                }
            }
        }
    }

    internal data class PhaseTab(val phase: RunPhase, val attempts: List<RunChoice>) {
        fun shown(current: JSONObject?): RunChoice? {
            if (attempts.isEmpty()) return null
            for (attempt in attempts) if (attempt.matches(current)) return attempt
            for (i in attempts.indices.reversed()) if (phase.primary(attempts.get(i).run))
                return attempts.get(i)
            return attempts.get(attempts.size - 1)
        }
    }

    internal enum class PhaseStatus(val icon: Int, val color: Int, val label: Int) {
        WORKING(R.drawable.ic_gear_six, FactoryStyle.BLUE, R.string.phase_working),
        ACCEPTANCE(R.drawable.ic_check_circle, FactoryStyle.PURPLE, R.string.phase_acceptance),
        FINISHED(R.drawable.ic_check_circle, FactoryStyle.GREEN, R.string.phase_finished),
        APPROVED(R.drawable.ic_check_circle, FactoryStyle.GREEN, R.string.phase_approved),
        NOT_APPROVED(R.drawable.ic_x, FactoryStyle.RED, R.string.phase_not_approved),
        FAILED(R.drawable.ic_x, FactoryStyle.RED, R.string.phase_failed),
        QUESTION(R.drawable.ic_question, FactoryStyle.PURPLE, R.string.phase_question),
        PAUSED(R.drawable.ic_pause, FactoryStyle.AMBER, R.string.phase_paused),
        QUEUED(R.string.phase_queued),
        WAITING_RUNNER(R.string.phase_waiting_runner),
        WAITING_REVIEW(R.string.phase_waiting_review),
        WAITING_INTEGRATION(R.string.phase_waiting_integration),
        BLOCKED(R.drawable.ic_warning_circle, FactoryStyle.RED, R.string.phase_blocked),
        IDLE(0, FactoryStyle.MUTED, R.string.phase_idle);

        constructor(waitingLabel: Int) : this(R.drawable.ic_clock, FactoryStyle.AMBER, waitingLabel)
    }

    fun runnerName(id: String): String? =
        snapshot.optJSONObject("runner_names")?.optString(id)?.takeIf { it.isNotBlank() }
            ?: find("runners", id)?.optString("name")?.takeIf { it.isNotBlank() }

    internal data class DirectActivity(
        val label: String,
        val working: Boolean,
        val failed: Boolean,
    ) {

        constructor(label: String, working: Boolean) : this(label, working, false)

        fun color(): Int {
            return if (failed) FactoryStyle.RED
            else if (working) FactoryStyle.BLUE
            else if (label.startsWith("Wartet auf ")) FactoryStyle.AMBER
            else
                when (label) {
                    "Eingabe nötig",
                    "Deine Antwort erforderlich",
                    "Freigabe erforderlich",
                    "Bereit" -> FactoryStyle.PURPLE
                    "Neuer Chat" -> FactoryStyle.MUTED
                    "Projekt pausiert" -> FactoryStyle.AMBER
                    "Prompt wartet auf den aktuellen Turn",
                    "In Warteschlange" -> FactoryStyle.AMBER
                    "Keine Verbindung zur Factory.",
                    "Warte auf Runner-Verbindung …" -> FactoryStyle.AMBER
                    "Fertig" -> FactoryStyle.GREEN
                    else -> Companion.pillColor(label)
                }
        }
    }

    internal enum class DirectsAttention(val icon: Int, val color: Int, val hint: String) {
        IDLE(0, FactoryStyle.BLUE, ""),
        WORKING(R.drawable.ic_gear_six, FactoryStyle.BLUE, "Arbeitende Sessions"),
        WORKING_NEEDS_INPUT(R.drawable.ic_gear_six, FactoryStyle.PURPLE, "Eingabe nötig"),
        NEEDS_INPUT(R.drawable.ic_chat_circle_text, FactoryStyle.PURPLE, "Bereit"),
    }

    internal enum class OverviewAttention(val color: Int, val hint: String) {
        COMPLETED(FactoryStyle.GREEN, "Bereit"),
        WAITING_ACCEPTANCE(FactoryStyle.PURPLE, IntentState.WaitingAcceptance.de),
        WAITING_NORMAL(FactoryStyle.BLUE, "Intents warten auf Technik"),
        WAITING(FactoryStyle.AMBER, "Intents warten auf Technik"),
        WORKING(FactoryStyle.BLUE, "Factory arbeitet"),
        QUESTIONS(FactoryStyle.PURPLE, "Antwort oder Entscheidung erforderlich"),
        BLOCKED(FactoryStyle.RED, "Fehler beheben");

        fun icon(): Int {
            return if (this == WAITING || this == WAITING_NORMAL) R.drawable.ic_clock
            else if (this == WAITING_ACCEPTANCE) R.drawable.ic_check_circle
            else FactoryStyle.statusIcon(color)
        }
    }

    companion object {
        fun intentClarification(question: JSONObject?, ticket: JSONObject?): Boolean {
            if (ticket == null || "pending" != field(question, "state")) return false
            val external: JSONObject? = child(question, "external")
            val payload: JSONObject? = child(external, "payload")
            val source: String = field(ticket, "execution_command")
            return field(external, "external_id").startsWith("intent-clarification-") &&
                field(ticket, "id") == field(payload, "ticket_id") &&
                !source.isEmpty() &&
                source == field(payload, "source_command_id")
        }

        const val ROUTING: Int = 0
        const val EXECUTION: Int = 1
        const val VALIDATION: Int = 2
        const val RESULT: Int = 3
        const val CURRENT: Int = 0
        const val DRAFT: Int = 1
        const val ARCHIVE: Int = 2
        internal const val PUBLICATION_PREPARED = "[yoloforge:publication-prepared]"
        const val DISCUSSION_OPEN_NOTE: String = "Diskussion offen"

        fun state(ticket: JSONObject?): IntentState {
            try {
                return IntentState.parse(field(ticket, "status"))
            } catch (unknown: IllegalArgumentException) {
                throw IncompatibleServer()
            }
        }

        fun permits(ticket: JSONObject?, action: String?): Boolean {
            return ticket != null && state(ticket).permits(action)
        }

        fun composerProjectKnowledge(saved: JSONObject?): Boolean {
            // A fresh composer opts in; legacy drafts without the field used to be off.
            return saved == null || saved.optBoolean("include_project_knowledge")
        }

        fun milestoneStatus(status: IntentState, working: Boolean, index: Int): MilestoneStatus {
            if (index == status.milestoneInput) return MilestoneStatus.INPUT
            if (index == 3 && status == IntentState.WaitingAcceptance)
                return MilestoneStatus.NOT_NEEDED
            if (index < status.completedMilestones) return MilestoneStatus.COMPLETE
            if (status.milestoneInput < 0 && working && index == status.completedMilestones)
                return MilestoneStatus.WORKING
            return MilestoneStatus.OPEN
        }

        fun discussionIntent(ticket: JSONObject?): Boolean {
            return ticket != null &&
                state(ticket).code.startsWith("discussion_") &&
                state(ticket) != IntentState.DiscussionClosed
        }

        fun lifecycle(ticket: JSONObject?): String {
            return state(ticket).lifecycle
        }

        fun listPreview(prompt: String): String {
            val preview = StringJoiner("\n")
            for (line in
                prompt
                    .split("\\r?\\n".toRegex())
                    .dropLastWhile { it.isEmpty() }
                    .toTypedArray()) if (
                line.codePoints().anyMatch { c ->
                    !Character.isWhitespace(c) && !Character.isSpaceChar(c)
                }
            )
                preview.add(line)
            return preview.toString()
        }

        fun validate(snapshot: JSONObject?) {
            if (
                snapshot == null ||
                    !contains(snapshot.optJSONArray("server_capabilities"), IntentState.CAPABILITY)
            )
                throw IncompatibleServer()
            val tickets = snapshot.optJSONArray("tickets")
            if (tickets != null)
                for (i in 0..<tickets.length()) {
                    val ticket = tickets.optJSONObject(i)
                    if (ticket == null) throw IncompatibleServer()
                    state(ticket)
                }
        }

        fun records(array: JSONArray?): MutableList<JSONObject> {
            val result: MutableList<JSONObject> = ArrayList<JSONObject>()
            if (array != null)
                for (i in 0..<array.length()) {
                    val item = array.optJSONObject(i)
                    if (item != null) result.add(item)
                }
            return result
        }

        fun field(`object`: JSONObject?, key: String?): String {
            return if (`object` == null || `object`.isNull(key)) "" else `object`.optString(key)
        }

        fun visibleRoutingNote(ticket: JSONObject?): String {
            val note: String = field(ticket, "routing_note")
            return if (DISCUSSION_OPEN_NOTE == note || "Entwurf — noch nicht freigegeben" == note)
                ""
            else note
        }

        fun intentHasBlocker(ticket: JSONObject?): Boolean {
            if (ticket == null) return false
            val status: IntentState = state(ticket)
            return "error" == status.pillStatus() ||
                status == IntentState.RecoveryQueued ||
                status == IntentState.MergerExhausted
        }

        fun child(`object`: JSONObject?, key: String?): JSONObject? {
            return if (`object` == null) null else `object`.optJSONObject(key)
        }

        fun spec(command: JSONObject?): JSONObject? {
            return child(command, "agent_spec")
        }

        fun role(command: JSONObject?): String {
            return field(spec(command), "role")
        }

        fun factoryAgentName(role: String?): String {
            return when (role) {
                "merger",
                "approved-publication" -> "Integrator"
                "orchestrator",
                "orchestrator-question",
                "orchestrator-memory" -> "Orchestrator"
                "memorizer" -> "Memorizer"
                "supervisor" -> "Supervisor"
                "reviewer" -> "Reviewer"
                else -> ""
            }
        }

        fun orchestratorRole(role: String): Boolean {
            return when (role) {
                "orchestrator",
                "orchestrator-question",
                "orchestrator-memory" -> true
                else -> false
            }
        }

        fun root(command: JSONObject?): String {
            val root: String = field(child(spec(command), "continuation"), "root_command_id")
            return if (root.isEmpty()) field(command, "id") else root
        }

        fun valueAgentName(role: String): String {
            return when (role) {
                "implementer" -> "Implementer"
                "reviewer" -> "Reviewer"
                "merger",
                "integrator" -> "Integrator"
                "direct" -> "Chat"
                "release-agent" -> "Projekt-Engineer"
                "supervisor" -> "Supervisor"
                "orchestrator",
                "orchestrator-question" -> "Orchestrator"
                "memorizer",
                "orchestrator-memory" -> "Memorizer"
                else -> role
            }
        }

        fun runRole(command: JSONObject?): String {
            return when (role(command)) {
                "orchestrator",
                "orchestrator-question" -> "Orchestrator"
                "reviewer" -> "Reviewer"
                "merger" ->
                    if (field(spec(command), "prompt").startsWith("factory_direct_merge="))
                        "Git Merge"
                    else "Integrator"

                "approved-publication" -> "Git Merge"
                "supervisor" -> "Supervisor"
                "memorizer",
                "orchestrator-memory" -> "Memorizer"
                "direct" -> "Chat"
                "release-agent" -> "Projekt-Engineer"
                else -> "Implementer"
            }
        }

        fun agent(command: JSONObject?): Boolean {
            return "run_agent" == field(command, "kind")
        }

        fun live(command: JSONObject?): Boolean {
            return mutableListOf<String>("pending", "accepted").contains(field(command, "state"))
        }

        fun phase(command: JSONObject?): String {
            return field(child(command, "agent_progress"), "phase")
        }

        internal fun result(command: JSONObject?): JSONObject? {
            return child(child(command, "result"), "agent")
        }

        internal fun readOnly(command: JSONObject?): Boolean {
            return spec(command) != null && spec(command)!!.optBoolean("read_only")
        }

        fun contains(array: JSONArray?, key: String): Boolean {
            if (array != null)
                for (i in 0..<array.length()) if (key == array.optString(i)) return true
            return false
        }

        internal fun unknownActiveAnswer(run: JSONObject?, question: JSONObject?): Boolean {
            return "accepted" == field(run, "state") && "unknown" == field(question, "state")
        }

        fun blocksImplementationPrompt(ticket: JSONObject?): Boolean {
            return ticket != null &&
                "Validation" == state(ticket).column &&
                ("recovery_queued" != state(ticket).lifecycle)
        }

        fun canRestartImplementation(ticket: JSONObject?, run: JSONObject?): Boolean {
            return permits(ticket, "implementation_prompt") &&
                agent(run) &&
                spec(run) != null &&
                mutableListOf<String>("", "implementer").contains(role(run)) &&
                !discussion(run) &&
                !readOnly(run)
        }

        fun hasReviewSnapshot(command: JSONObject?): Boolean {
            val lines = field(result(command), "summary").lineSequence().toList()
            return "succeeded" == field(command, "state") &&
                "succeeded" == field(result(command), "phase") &&
                lines.firstOrNull() == PUBLICATION_PREPARED &&
                lines.drop(1).firstOrNull { it != "[yoloforge:no-git-changes]" } !=
                    "[yoloforge:session-stopped]"
        }

        fun retryable(t: JSONObject?, c: JSONObject?): Boolean {
            return t != null &&
                c != null &&
                state(t).canRetry(field(c, "kind"), field(c, "state"), role(c))
        }

        fun discussion(run: JSONObject?): Boolean {
            val spec: JSONObject? = spec(run)
            return spec != null && spec.optBoolean("discussion")
        }

        internal fun sessionStage(run: JSONObject?): Boolean {
            return discussion(run) || "Implementer" == runRole(run)
        }

        internal fun reviewerStage(run: JSONObject?): Boolean {
            return "Reviewer" == runRole(run)
        }

        internal fun mergerStage(run: JSONObject?): Boolean {
            return "Integrator" == runRole(run)
        }

        fun factoryHandoff(q: JSONObject?): Boolean {
            if (q == null) return false
            val external = q.optJSONObject("external")
            val payload = if (external == null) null else external.optJSONObject("payload")
            return external != null &&
                "permission" == external.optString("kind") &&
                payload != null &&
                "factory_handoff" == payload.optString("action")
        }

        fun factoryHandoffStatus(q: JSONObject): Int {
            val answer = q.optJSONObject("answer")
            if (answer != null && "reject" == answer.optString("decision"))
                return R.string.open_code_handoff_postponed
            return when (field(q, "state")) {
                "answer_queued" -> R.string.open_code_handoff_confirming
                "answered" -> R.string.open_code_handoff_requested
                "rejected" -> R.string.open_code_handoff_retrying
                "unknown" -> R.string.open_code_handoff_reconcile
                else -> R.string.open_code_handoff_processing
            }
        }

        fun answerQueued(q: JSONObject?): Boolean {
            return !factoryHandoff(q) && "answer_queued" == field(q, "state")
        }

        fun factoryHandoffTransferred(
            command: JSONObject?,
            commands: MutableList<JSONObject>,
        ): Boolean {
            val id: String = field(command, "id")
            return !id.isEmpty() &&
                commands.stream().anyMatch { next: JSONObject? ->
                    "reviewer" == role(next) && id == field(spec(next), "review_source")
                }
        }

        fun factoryHandoffReceipt(
            context: Context,
            q: JSONObject,
            command: JSONObject?,
            transferred: Boolean,
        ): String {
            val answer: JSONObject? = child(q, "answer")
            val spec: JSONObject? = spec(command)
            if (answer != null && "reject" == field(answer, "decision"))
                return context.getString(factoryHandoffStatus(q))
            val target =
                if (spec == null) null
                else
                    when (field(spec, "role")) {
                        "",
                        "implementer" ->
                            context.getString(R.string.open_code_handoff_reviewer_via_factory)
                        else -> null
                    }
            if (target == null) return context.getString(factoryHandoffStatus(q))
            if (
                field(command, "state") != "failed" &&
                    !(field(command, "state") == "succeeded" && transferred) &&
                    field(q, "state") != "answered"
            )
                return context.getString(factoryHandoffStatus(q))
            return context.getString(
                when (field(command, "state")) {
                    "succeeded" ->
                        if (transferred) R.string.open_code_handoff_to
                        else R.string.open_code_handoff_preparing
                    "failed" -> R.string.open_code_handoff_failed
                    else -> R.string.open_code_handoff_preparing
                },
                target,
            )
        }

        internal fun publicationBlocked(command: JSONObject?): Boolean {
            val summary: String = field(result(command), "summary")
            return summary.startsWith("[yoloforge:publication-conflict]") ||
                summary.startsWith("[yoloforge:publication-blocked]") ||
                summary.contains(
                    "Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:"
                )
        }

        fun directOpen(direct: JSONObject?): Boolean {
            return direct != null && "archived" != field(direct, "state")
        }

        internal fun promptWait(run: JSONObject?): DirectActivity? {
            if ("starting" != phase(run)) return null
            val summary: String = field(child(run, "agent_progress"), "summary")
            if ("In Warteschlange" == summary)
                return DirectActivity("Antwort wird vorbereitet …", true)
            if (
                mutableListOf<String>(
                        "Wartet auf Zustellung",
                        "Wartet auf den Prompt im OpenCode-Verlauf",
                    )
                    .contains(summary) || summary.startsWith("direct-start:send:")
            )
                return DirectActivity("Antwort wird vorbereitet …", true)
            return null
        }

        fun acceptedPromptActivity(
            current: DirectActivity,
            awaitingExecution: Boolean,
        ): DirectActivity =
            if (awaitingExecution && current.label == "Fertig")
                DirectActivity("Antwort wird vorbereitet …", true)
            else current

        internal fun directStartupLabel(summary: String): String? {
            if (!summary.startsWith("direct-start:")) {
                if (summary.startsWith("Wartet auf MCP: "))
                    return "Warte auf MCP: " + summary.substring("Wartet auf MCP: ".length)
                return if (TextPolicy.blank(summary)) null else summary
            }
            val parts =
                summary
                    .substring("direct-start:".length)
                    .split(":".toRegex(), limit = 2)
                    .toTypedArray()
            val detail: String? = if (parts.size == 2) parts[1] else ""
            return when (parts[0]) {
                "clone" -> "Klone Repository"
                "fetch" -> "Aktualisiere Git-Stand"
                "init_repository" -> "Initialisiere Repository"
                "worktree" -> "Lege Worktree an"
                "harness" -> "Richte OpenCode-Konfiguration ein"
                "runner" -> "Warte auf Runner"
                "opencode" -> "Prüfe OpenCode"
                "opencode_retry" -> "OpenCode nicht erreichbar – erneuter Versuch"
                "session" -> "Erstelle Session"
                "mcp" -> "Verbinde MCP: " + detail
                "mcp_wait" -> "Warte auf MCP: " + detail
                "send" -> "Sende Prompt an OpenCode"
                else -> summary
            }
        }

        fun directPromptReceived(command: JSONObject?): Boolean {
            return "run_agent" == field(command, "kind") &&
                ("succeeded" == field(command, "state") ||
                    "accepted" == field(command, "state") &&
                        mutableListOf<String>("running", "waiting_input", "finalizing", "succeeded")
                            .contains(phase(command)))
        }

        fun implementationFollowupStatus(ticket: JSONObject?, revision: Long): String {
            if (
                ticket == null ||
                    ticket.optLong("revision", -1) < revision ||
                    state(ticket) == IntentState.ImplementationQueued
            )
                return "Folgeprompt eingereiht. Warte auf die Implementer-Session …"
            val note: String = visibleRoutingNote(ticket)
            return state(ticket).label(true) +
                (if (note.isEmpty() || "Folgeprompt zur Umsetzung eingereiht." == note) ""
                else "\n" + note)
        }

        fun analyzing(ticket: JSONObject?): Boolean {
            if (
                ticket == null ||
                    !IntentText.hasPrompt(ticket) ||
                    !field(ticket, "intent_title").isEmpty()
            )
                return false
            return when (state(ticket)) {
                IntentState.Backlog,
                IntentState.Ready,
                IntentState.DispatchPreparing,
                IntentState.Dispatching -> true
                else -> false
            }
        }

        fun activityFinished(command: JSONObject?): Boolean {
            return mutableSetOf<String>("succeeded", "failed").contains(field(command, "state"))
        }

        fun activityStatus(command: JSONObject?): String {
            return when (field(command, "state")) {
                "pending" -> "Wartet auf Start"
                "succeeded" -> "Abgeschlossen"
                "failed" -> if ("interrupted" == phase(command)) "Abgebrochen" else "Fehlgeschlagen"
                else ->
                    when (phase(command)) {
                        "unknown",
                        "interrupted",
                        "failed",
                        "waiting_input" -> "Automatische Wiederherstellung"
                        "starting" -> "Wird gestartet"
                        "finalizing",
                        "succeeded" -> "Wird abgeschlossen"
                        "" -> "Wartet auf Runner-Rückmeldung"
                        else -> "In Bearbeitung"
                    }
            }
        }

        fun activityColor(command: JSONObject?): Int {
            if ("succeeded" == field(command, "state")) return FactoryStyle.GREEN
            if ("failed" == field(command, "state")) return FactoryStyle.MUTED
            return if (
                "pending" == field(command, "state") ||
                    mutableSetOf<String>("", "unknown", "interrupted", "failed", "waiting_input")
                        .contains(phase(command))
            )
                FactoryStyle.AMBER
            else FactoryStyle.BLUE
        }

        fun intentColor(ticket: JSONObject?): Int =
            intentColorAt(ticket, System.currentTimeMillis())

        internal fun intentColorAt(ticket: JSONObject?, now: Long): Int {
            if (
                state(ticket)
                    .presentationStatus(ticket?.optLong("state_changed_unix_ms") ?: 0L, now) ==
                    "waiting"
            )
                return FactoryStyle.BLUE
            return stateColor(state(ticket))
        }

        internal fun stateColor(state: IntentState): Int {
            return when (state.pillStatus()) {
                "ready" -> FactoryStyle.GREEN
                "working" -> FactoryStyle.BLUE
                "technical" ->
                    if (state.waitYellowAfterMs < 0) FactoryStyle.BLUE else FactoryStyle.AMBER
                "user" -> FactoryStyle.PURPLE
                "error" -> FactoryStyle.RED
                "inactive" -> FactoryStyle.MUTED
                else -> throw IncompatibleServer()
            }
        }

        internal fun indexedOverviewAttention(
            entry: JSONObject,
            now: Long = System.currentTimeMillis(),
        ): OverviewAttention? {
            return when (field(entry, "overview_attention")) {
                "completed" -> OverviewAttention.COMPLETED
                "waiting" ->
                    if (
                        !entry.isNull("overview_wait_yellow_at_ms") &&
                            now >= entry.optLong("overview_wait_yellow_at_ms")
                    )
                        OverviewAttention.WAITING
                    else OverviewAttention.WAITING_NORMAL
                "working" -> OverviewAttention.WORKING
                "questions" ->
                    if (entry.optBoolean("overview_waiting_acceptance"))
                        OverviewAttention.WAITING_ACCEPTANCE
                    else OverviewAttention.QUESTIONS
                "blocked" -> OverviewAttention.BLOCKED
                else -> null
            }
        }

        // Technical execution/history/question labels are not canonical Intent state labels.
        fun color(status: String): Int {
            if (
                status.contains("blockiert") ||
                    status == "Blockiert" ||
                    status.contains("Fehlgeschlagen") ||
                    status.contains("unterstützt") ||
                    status.contains("nicht bestätigt")
            )
                return FactoryStyle.RED
            if (
                status.startsWith("Wartet auf ") &&
                    (status != "Wartet auf Abnahme") &&
                    (status != "Wartet auf Eingabe") ||
                    status.startsWith("Antwort gespeichert") ||
                    mutableSetOf<String>(
                            "Wartend",
                            "Eingereiht",
                            "Orchestrator wartet",
                            "Merger eingereiht",
                            "Git Merge eingereiht",
                            "Warten auf Session",
                            "Warten auf Merger",
                        )
                        .contains(status)
            )
                return FactoryStyle.AMBER
            if (
                status.contains("Entscheidung") ||
                    status.contains("Antwort") ||
                    status.contains("Abnahme") ||
                    mutableSetOf<String>(
                            "Offen",
                            "Eingabe nötig",
                            "Wartet auf Eingabe",
                            "Unbeantwortet",
                            "Teilweise beantwortet",
                            "Diskussion: Umsetzung einreihen",
                        )
                        .contains(status)
            )
                return FactoryStyle.PURPLE
            if (status.contains("offline") || status.contains("pausiert")) return FactoryStyle.AMBER
            if (status == "Fertig" || status == "Abgeschlossen") return FactoryStyle.GREEN
            if (status == "Entwurf" || status == "Abgebrochen") return FactoryStyle.MUTED
            return FactoryStyle.BLUE
        }

        fun pillColor(status: String): Int {
            for (state in IntentState.entries) if (state.de == status || state.en == status)
                return stateColor(state)
            val value = status.lowercase()
            if (
                value.contains("offline") ||
                    value.contains("deaktiviert") ||
                    value.contains("pausiert") ||
                    mutableSetOf<String>(
                            "Entwurf",
                            "Abgebrochen",
                            "Archiv",
                            "Archiviert",
                            "Geschlossen",
                            "Session geschlossen",
                            "Runtime beendet",
                        )
                        .contains(status)
            )
                return FactoryStyle.MUTED
            if (
                value.contains("fehlgeschlagen") ||
                    value.contains("blockiert") ||
                    value.contains("abgelehnt")
            )
                return FactoryStyle.RED
            if (
                value.contains("wartet auf opencode") ||
                    value.contains("antwort gespeichert") ||
                    value.contains("wiederholung") ||
                    value.contains("eingereiht") ||
                    value.contains("wartet auf runner") ||
                    value.contains("wartet auf session") ||
                    value.contains("wartet auf start") ||
                    value.contains("orchestrator wartet") ||
                    value.contains("wartet auf laufzeit") ||
                    value.contains("wartet auf ausführungsumgebung") ||
                    value.contains("warte auf") ||
                    value == "wartend"
            )
                return FactoryStyle.AMBER
            if (
                value.contains("antwort") ||
                    value.contains("entscheidung") ||
                    value.contains("abnahme") ||
                    value.contains("eingabe") ||
                    value.contains("einreichen") ||
                    value == "offen"
            )
                return FactoryStyle.PURPLE
            return when (status) {
                "Abgeschlossen",
                "Fertig",
                "Beantwortet",
                "Bereit",
                "Synchron",
                "Verbunden" -> FactoryStyle.GREEN
                else -> FactoryStyle.BLUE
            }
        }
    }
}
