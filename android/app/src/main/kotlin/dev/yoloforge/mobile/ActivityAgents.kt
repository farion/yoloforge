package dev.yoloforge.mobile

import androidx.core.view.size

import android.content.Intent
import android.graphics.Typeface
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.HeaderNavigation.addAction
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.Companion.PROJECT_AGENTS
import dev.yoloforge.mobile.MainActivity.ProjectAgent
import dev.yoloforge.mobile.MainActivity.ProjectAgentStatus
import dev.yoloforge.mobile.MainActivity.Work
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.Updates.latest
import java.util.function.Consumer
import java.util.function.IntConsumer
import java.util.stream.Collectors
import org.json.JSONArray
import org.json.JSONObject

/** Owns its polling lifecycle; metadata events must not recreate this page. */
internal class ProjectAgentsPage(private val project: String, private val online: Boolean) {
    var initialReadPending = online
        private set

    fun matches(project: String?, online: Boolean): Boolean = this.project == project && this.online == online
    fun readFinished() { initialReadPending = false }
}

internal fun MainActivity.projectAgents(force: Boolean = false) {
    if (showEmptyProjectPage()) return
    if (projectId == null) {
        projectPage(null)
        return
    }
    val currentPage = agentsPage
    if (!force && currentPage?.matches(projectId, online) == true) {
        if (!currentPage.initialReadPending) loading(false)
        return
    }
    section = Section.ACTIVITY
    sectionScreen("Agenten")
    agentsPage = ProjectAgentsPage(projectId!!, online)
    val cards = column()
    page!!.addView(cards)
    val directCard = column()
    page!!.addView(directCard)
    val project = projectId
    val started = generation
    renderDirectAgent(directCard, project, null, R.string.project_agent_loading)
    if (online) renderProjectAgents(project!!, started, cards, directCard, null)
}

internal fun MainActivity.openNavigationAgent(project: String, role: ProjectAgent) {
    closeFlyout()
    val started = generation
    readProjectAgents(project, started, Consumer { data ->
        val sessions: MutableList<JSONObject> =
            ArrayList<JSONObject>(records(data!!.optJSONArray("sessions")))
        sessions.removeIf { s -> role.key != s!!.optString("role") }
        if (!sessions.isEmpty()) openAgentSession(
            project,
            role.key,
            role.name!!,
            sessions.get(0)!!,
            sessions
        )
        else OptionMessageDialog(
            this,
            requireNotNull(role.name),
            "Noch keine Session",
            "Schließen"
        ).show()
    }, Runnable { toast(getString(R.string.project_agent_load_failed)) })
}

internal fun MainActivity.renderProjectAgents(
    project: String,
    started: Int,
    cards: LinearLayout,
    directCard: LinearLayout,
    previous: String?
) {
    if (previous == null) contentLoading("Die Agenten werden gerade geladen.")
    readProjectAgents(
        previous == null,
        project,
        started,
        Consumer readProjectAgents@{ data ->
            agentsPage?.readFinished()
            val current = online.toString() + ":" + data
            connectionHandler.postDelayed(Runnable {
                if (generation == started && !isDestroyed()) renderProjectAgents(
                    project,
                    started,
                    cards,
                    directCard,
                    current
                )
            }, 5000)
            if (current == previous) return@readProjectAgents
            renderDirectAgent(
                directCard,
                project,
                data!!.optJSONArray("working_directs"),
                R.string.project_agent_direct_unavailable
            )
            cards.removeAllViews()
            val all: MutableList<JSONObject> = records(data.optJSONArray("sessions"))
            for (role in PROJECT_AGENTS) {
                val assignments: MutableList<JSONObject> =
                    records(data.optJSONArray(role!!.key))
                val sessions: MutableList<JSONObject> = ArrayList<JSONObject>(all)
                sessions.removeIf { s -> role.key != s!!.optString("role") }
                val latest = if (sessions.isEmpty()) null else sessions.get(0)
                val scoped = role.key == "implementer" || role.key == "reviewer"
                val status: ProjectAgentStatus =
                    projectAgentStatus(scoped, assignments.size, latest)
                val border =
                    if (scoped && assignments.isEmpty()) FactoryStyle.IDLE_AGENT_BORDER else if (status.color == FactoryStyle.MUTED) FactoryStyle.LINE else status.color
                val working = if (scoped)
                    assignments.stream()
                        .anyMatch { a -> a!!.optBoolean("working", true) }
                else
                    sessions.stream().anyMatch { s ->
                        when (s!!.optString("state")) {
                            "accepted", "finalizing" -> true
                            else -> false
                        }
                    }
                val cleanup = IntentFlow.child(data.optJSONObject("cleanup"), role.key)
                addAgentCard(
                    cards,
                    role,
                    status,
                    border,
                    online && working,
                    cleanup,
                    Runnable {
                        if (scoped) agentAssignments(role.name!!, assignments)
                        else if (ProjectEngineer.isEngineer(role.key)) openProjectEngineer(
                            project
                        )
                        else if (latest != null) openAgentSession(
                            project,
                            role.key,
                            role.name!!,
                            latest,
                            sessions
                        )
                        else if ("merger" == role.key) projectMerger(project)
                        else OptionMessageDialog(
                            this,
                            requireNotNull(role.name),
                            requireNotNull(status.label),
                            "Schließen"
                        ).show()
                    })
            }
        },
        Runnable {
            agentsPage?.readFinished()
            renderDirectAgent(
                directCard,
                project,
                null,
                R.string.project_agent_load_failed
            )
        })
}

internal fun MainActivity.renderDirectAgent(
    card: LinearLayout,
    project: String?,
    assignments: JSONArray?,
    missingStatus: Int
) {
    card.removeAllViews()
    val role = ProjectAgent(
        "direct",
        "Chats",
        R.drawable.ic_terminal_window,
        getString(R.string.project_agent_direct_description)
    )
    val directs: MutableList<JSONObject> = records(assignments)
    val available = online && assignments != null
    val working = available && !directs.isEmpty()
    val label = if (available)
        getResources().getQuantityString(
            R.plurals.project_agent_direct_working,
            directs.size,
            directs.size
        )
    else
        getString(if (online) missingStatus else R.string.project_agent_offline)
    val color =
        if (working) FactoryStyle.BLUE else if (online && missingStatus == R.string.project_agent_load_failed) FactoryStyle.RED else FactoryStyle.MUTED
    addAgentCard(
        card,
        role,
        ProjectAgentStatus(label, color),
        if (available && !working) FactoryStyle.IDLE_AGENT_BORDER else if (color == FactoryStyle.MUTED) FactoryStyle.LINE else color,
        working,
        null,
        Runnable addAgentCard@{
            if (!available) {
                OptionMessageDialog(
                    this,
                    requireNotNull(role.name),
                    label,
                    getString(android.R.string.cancel)
                ).show()
                return@addAgentCard
            }
            if (directs.isEmpty()) {
                OptionMessageDialog(
                    this,
                    requireNotNull(role.name),
                    getString(R.string.project_agent_direct_empty),
                    getString(android.R.string.cancel)
                ).show()
                return@addAgentCard
            }
            ChoicePickerDialog(
                this,
                requireNotNull(role.name),
                directs.stream().map<String> { direct ->
                    var title = IntentFlow.field(direct, "title")
                    val reference = IntentFlow.field(direct, "reference")
                    if (title.isEmpty()) title =
                        getString(R.string.project_agent_direct_fallback_title)
                    if (reference.isEmpty()) title else reference + " · " + title
                }.collect(Collectors.toList()),
                -1,
                true,
                null,
                IntConsumer { index ->
                    loadDirectSession(
                        directs.get(index).optString("id"), project, null
                    )
                },
                getString(android.R.string.cancel)
            ).show()
        })
}

internal fun MainActivity.addAgentCard(
    list: LinearLayout,
    role: ProjectAgent,
    status: ProjectAgentStatus,
    border: Int,
    working: Boolean,
    cleanup: JSONObject?,
    open: Runnable
) {
    val steerable = IntentFlow.factoryAgentName(role.key).isEmpty()
    val cleanupError = IntentFlow.field(cleanup, "error")
    collectionContent(list, listOf(role.name.orEmpty(), status.label.orEmpty(), role.description.orEmpty(), cleanupError)) {
        AgentCardScreen(role.name.orEmpty(), role.description.orEmpty(), role.icon, status.label.orEmpty(),
            status.color, border, working, if (steerable) getString(R.string.project_agent_steerable) else null,
            cleanupError, open::run)
    }
}

internal fun MainActivity.reportAgentCleanupErrors(project: String?, data: JSONObject) {
    val cleanup = data.optJSONObject("cleanup")
    for (role in mutableListOf<String>(
        "merger",
        "engineer",
        "orchestrator",
        "memorizer",
        "supervisor"
    )) {
        val key = project + "/" + role
        val error = IntentFlow.field(IntentFlow.child(cleanup, role), "error")
        val previous = agentCleanupErrors.put(key, error)
        if (ProjectAutomation.newCleanupError(previous, error)) toast(error)
    }
}

internal fun MainActivity.readProjectAgents(
    project: String?,
    started: Int,
    render: Consumer<JSONObject>,
    onFailure: Runnable
) {
    readProjectAgents(false, project, started, render, onFailure)
}

internal fun MainActivity.readProjectAgents(
    navigation: Boolean,
    project: String?,
    started: Int,
    render: Consumer<JSONObject>,
    onFailure: Runnable
) {
    val read = MainActivity.Work {
        try {
            val data = api().request("GET", "/v1/projects/" + project + "/agents", null)
            ui(Runnable ui@{
                if (generation == started) {
                    if (navigation) loading(false)
                    reportAgentCleanupErrors(project, data)
                    render.accept(data)
                }
            })
        } catch (failure: Exception) {
            ui(Runnable ui@{
                if (generation == started) {
                    if (navigation) loading(false)
                    onFailure.run()
                    reportReadFailure(failure, "Agenten konnten nicht geladen werden.")
                    button("Erneut versuchen", Runnable { this.projectAgents(force = true) })
                }
            })
        }
    }
    if (navigation) navigationRead(read) else background(read)
}

internal fun MainActivity.agentAssignments(title: String, assignments: MutableList<JSONObject>) {
    if (assignments.isEmpty()) {
        OptionMessageDialog(this, title, "Keine aktiven Intents.", "Schließen").show()
        return
    }
    ChoicePickerDialog(this, title, assignments.stream().map<String> { a ->
        val key = a!!.optString("key", "")
        val name = a.optString("title")
        if (key.isEmpty()) name else key + ": " + name
    }.collect(Collectors.toList()), -1, true, null, IntConsumer { index ->
        val id = assignments.get(index).optString("id")
        val open = Runnable {
            val ticket = find("tickets", id)
            if (ticket != null) openIntentCard(ticket)
        }
        if (selectedContext(id, null, open)) open.run()
    }, "Schließen").show()
}

internal fun MainActivity.openAgentSession(
    project: String,
    role: String?,
    name: String,
    row: JSONObject,
    sessions: MutableList<JSONObject>
) {
    val currentEngineer = ProjectEngineer.direct(array("directs"), project)
    if (ProjectEngineer.isEngineer(role) && row.optString("root") == IntentFlow.field(currentEngineer, "root_command_id")) {
        openProjectEngineer(project)
        return
    }
    val root = row.optString("root")
    val id = row.optString("latest")
    val open = Runnable { openAgentSession(project, role, name, row, sessions) }
    if (!selectedContext(
            null,
            root,
            "OpenCode",
            Runnable { this.projectAgents() },
            open
        )
    ) return
    val command = find("commands", id)
    if (command == null) {
        projectAgents()
        toast("Session ist nicht mehr verfügbar.")
        return
    }
    if ("merger" == role && sessions.get(0) === row) projectMerger(project)
    else session(command, null, Runnable { this.projectAgents() })
    addAgentSessionActions(screenHeader!!, project, role, name, row, sessions)
}

internal fun MainActivity.addAgentSessionActions(
    header: LinearLayout,
    project: String,
    role: String?,
    name: String,
    row: JSONObject,
    sessions: MutableList<JSONObject>
) {
    if ("engineer" == role) {
        loadEngineerSessionActions(header, project, row.optString("root"))
        return
    }
    addAction(header, agentSessionPicker(project, role, name, row, sessions), false)
    addAgentSessionCleanup(header, project, role)
}

internal fun MainActivity.agentSessionPicker(
    project: String,
    role: String?,
    name: String,
    row: JSONObject?,
    sessions: MutableList<JSONObject>
): NavigationActionView {
    return iconButton(
        R.drawable.ic_list_checks,
        "Sessions auswählen",
        Runnable { showAgentSessionPicker(project, role, name, row, sessions) })
}

internal fun MainActivity.showAgentSessionPicker(
    project: String,
    role: String?,
    name: String,
    row: JSONObject?,
    sessions: MutableList<JSONObject>
) {
    ChoicePickerDialog(
        this,
        name,
        sessions.stream()
            .map<String> { s -> date(s!!.optLong("created_unix_ms")) }
            .collect(Collectors.toList()),
        sessions.indexOf(row),
        true,
        null,
        IntConsumer { index ->
            openAgentSession(
                project,
                role,
                name,
                sessions.get(index)!!,
                sessions
            )
        },
        "Schließen"
    ).show()
}

internal fun MainActivity.addAgentSessionCleanup(
    header: LinearLayout,
    project: String?,
    role: String?
): NavigationActionView {
    if (role != "engineer") showAgentCleanupNotice(project, role)
    val title = if ("engineer" == role)
        getString(R.string.engineer_clear_title)
    else
        if ("merger" == role) "Integrator-Verlauf leeren" else "Alte Sessions löschen"
    val delete = iconButton(header, if (role == "engineer") R.drawable.ic_plus else R.drawable.ic_trash, title, Runnable {
        compactConfirmation(
            title,
            (if ("engineer" == role)
                getString(R.string.engineer_clear_confirmation)
            else
                if ("merger" == role)
                    "Beendete Integrator-Sessions und der Projektverlauf werden geleert. Laufende Arbeit ist geschützt. Intent-, Prüf- und Git-Protokolle bleiben erhalten."
                else
                    "Ältere beendete OpenCode-Sessions dieser Rolle werden dauerhaft gelöscht. Die aktuelle Session, laufende Arbeit und Intent-Logs bleiben erhalten."),
            if ("engineer" == role) getString(R.string.engineer_clear_action) else "Löschen",
            Runnable {
                try {
                    write(
                        "/v1/projects/" + project + "/agents/" + role + if (role == "engineer") "/reset" else "/cleanup",
                        newRequest()
                    )
                } catch (failure: Exception) {
                    toast("Löschauftrag konnte nicht gespeichert werden.")
                }
            })
    })
    delete.blocked = if (online) null else "Keine Verbindung zur Factory."
    return delete
}

internal fun MainActivity.showAgentCleanupNotice(project: String?, role: String?) {
    val key = project + "/" + role
    if (page!!.findViewWithTag<View?>("agent-cleanup/" + key) != null) return
    val notice = CollectionContent(this)
    notice.setTag("agent-cleanup/" + key)
    val cached = agentCleanupErrors.getOrDefault(key, "")
    notice.show(listOf(cached.orEmpty())) { IntentLiteralScreen(cached.orEmpty(), FactoryStyle.RED) }
    notice.setVisibility(if (cached!!.isEmpty()) View.GONE else View.VISIBLE)
    page!!.addView(notice, 0)
    val started = generation
    val poll: Runnable = object : Runnable {
        override fun run() {
            if (generation != started || isDestroyed()) return
            if (!foreground || !online) {
                connectionHandler.postDelayed(this, 5000)
                return
            }
            background(MainActivity.Work {
                var data: JSONObject? = null
                try {
                    data = api().request("GET", "/v1/projects/" + project + "/agents", null)
                } catch (failure: Exception) {
                    Log.w("YoloForge", "Cleanup status read failed", failure)
                }
                val loaded = data
                ui(Runnable ui@{
                    if (generation != started || isDestroyed()) return@ui
                    if (loaded != null) {
                        reportAgentCleanupErrors(project, loaded)
                        val error = IntentFlow.field(
                            IntentFlow.child(
                                loaded.optJSONObject("cleanup"),
                                role
                            ), "error"
                        )
                        notice.show(listOf(error)) { IntentLiteralScreen(error, FactoryStyle.RED) }
                        notice.setVisibility(if (error.isEmpty()) View.GONE else View.VISIBLE)
                    }
                    connectionHandler.postDelayed(this, 5000)
                })
            })
        }
    }
    poll.run()
}

internal fun MainActivity.loadEngineerSessionActions(
    header: LinearLayout,
    project: String?,
    root: String?
) {
    if (project == null) return
    addAgentSessionCleanup(header, project, "engineer")
    iconButton(header, R.drawable.ic_list_checks, "Sessions auswählen", Runnable {
        val started = generation
        readProjectAgents(project, started, Consumer { data ->
            val sessions = records(data.optJSONArray("sessions"))
            sessions.removeIf { it.optString("role") != "engineer" }
            val selected = sessions.firstOrNull { it.optString("root") == root }
            showAgentSessionPicker(project, "engineer", "Engineer", selected, sessions)
        }, Runnable { toast(getString(R.string.project_agent_load_failed)) })
    })
}

internal fun MainActivity.openIntentIntegration(ticket: JSONObject?, back: Runnable?) {
    val phase = IntentFlow(snapshot).integrationTab(ticket)
    session(if (phase == null) null else phase.shown(null)!!.run(), ticket, back, -1, true)
}

internal fun MainActivity.openOrchestrator(ticket: JSONObject?, back: Runnable?) {
    session(null, ticket, back, -1, false, IntentPane.ORCHESTRATOR)
}
