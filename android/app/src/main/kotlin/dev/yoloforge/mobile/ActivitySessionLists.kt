package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.core.view.isNotEmpty
import dev.yoloforge.mobile.ImageAttachments.thumbnail
import java.util.UUID
import java.util.concurrent.Callable
import java.util.stream.Collectors
import kotlin.math.max
import org.json.JSONObject

internal fun MainActivity.intentIntegrationData(owner: JSONObject?): JSONObject? {
    val context = IntentFlow.child(snapshot, "_intent_context")
    return if (
        owner != null &&
            IntentFlow.field(owner, "id") ==
                IntentFlow.field(IntentFlow.child(context, "intent"), "id")
    )
        IntentFlow.child(context, "integration")
    else null
}

internal fun MainActivity.intentIntegrationLabel(target: LinearLayout, text: String, color: Int) {
    collectionContent(target, listOf(text)) { TranscriptDetailText(text, color) }
}

internal fun MainActivity.intentDetailBlankLine(target: LinearLayout) {
    collectionContent(target) { TranscriptDetailSpace() }
}

internal fun MainActivity.intentDetailToggle(
    target: LinearLayout,
    name: String?,
    enabled: Boolean,
) {
    val label = name.orEmpty() + ": " + if (enabled) "Aktiviert" else "Deaktiviert"
    collectionContent(target, listOf(label)) { TranscriptDetailToggle(name.orEmpty(), enabled) }
}

internal fun MainActivity.promptImageThumbnails(
    target: LinearLayout,
    images: MutableList<JSONObject>,
    inset: Boolean,
    changed: (() -> Unit)? = null,
) {
    if (images.isEmpty()) return
    val tiles = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    if (inset) OpenCodeTranscript.insetLog(tiles)
    for (image in images) {
        val tile =
            thumbnail(
                this,
                image,
                Callable { promptImageBytes(image) },
                {
                    previewImage(
                        image,
                        true,
                        if (changed == null) null
                        else
                            fun() {
                                images.remove(image)
                                changed()
                            },
                    )
                },
            )
        val params = LinearLayout.LayoutParams(-1, -2)
        if (tiles.isNotEmpty()) params.topMargin = dp(8)
        tiles.addView(tile, params)
    }
    if (inset) addControl(target, tiles, true)
    else target.addView(tiles, LinearLayout.LayoutParams(-1, -2))
}

internal fun MainActivity.sessionTitle(command: JSONObject): String {
    if ("release-agent" == IntentFlow.role(command)) return IntentFlow.runRole(command)
    val progress = command.optJSONObject("agent_progress")
    val titles = snapshot!!.optJSONObject("session_titles")
    if (titles != null) {
        var id = if (progress == null) "" else progress.optString("session_id")
        if (id.isEmpty()) id = "ses_factory_" + sessionRoot(command).replace("-", "")
        val title = titles.optString(id)
        if (!title.isEmpty()) return title
    }
    val stream = find("streams", command.optString("stream_id"))
    return if (stream == null) "OpenCode" else stream.optString("goal", "OpenCode")
}

internal fun MainActivity.sessionClosed(command: JSONObject): Boolean {
    for (closure in records(array("session_closures"))) if (
        sessionRoot(command) == closure.optString("root_command_id")
    )
        return true
    for (direct in records(array("directs"))) if (
        command.optString("id") == direct.optString("current_command_id")
    )
        return "archived" == direct.optString("state")
    return false
}

internal fun MainActivity.createDirect(
    project: String? = projectId,
    initialPrompt: String? = null,
) {
    if (!online || project == null) return
    try {
        write(
            "POST",
            "/v1/directs",
            JSONObject().put("request_id", UUID.randomUUID().toString()).put("project_id", project),
            initialChatPrompt = initialPrompt,
        )
    } catch (e: Exception) {
        toast("Chat konnte nicht angelegt werden.")
    }
}

internal fun MainActivity.sessionList() {
    if (showEmptyProjectPage()) return
    section = Section.SESSIONS
    if (chatListShell == null) {
        val header = sectionScreen("Chats", true, find("projects", projectId))
        cardPreviewToggle(header, chatPreview) {
            chatPreview = it
            sessionList()
        }
        chatListShell =
            ChatListShell(this) { archived ->
                    if (sessionArchive != archived) {
                        sessionArchive = archived
                        sessionList()
                    }
                }
                .also { page.addView(it.view) }
    }
    val shell = requireNotNull(chatListShell)
    shell.filters(sessionArchive, loadedView?.response?.optJSONObject("direct_counts"))
    if (
        !scopedView(
            "sessions",
            "",
            "directs",
            sessionArchive,
            "active",
            { this.sessionList() },
            retainedRows = shell.rows,
        )
    ) {
        shell.loading()
        return
    }
    shell.rows.removeAllViews()
    val project = find("projects", projectId)
    if (project == null) {
        collectionContent(shell.rows, listOf("Wähle im Menü ein Projekt aus.")) {
            CollectionMessage("Wähle im Menü ein Projekt aus.")
        }
        return
    }
    val directs: MutableList<JSONObject> =
        records(array("directs"))
            .stream()
            .filter { d ->
                projectId == d!!.optString("project_id") && !d.optBoolean("release_agent")
            }
            .collect(Collectors.toList())
    val flow = intentFlow()
    val list = shell.rows
    var empty = true
    for (direct in ChatListOrdering.ordered(directs)) {
        if (sessionArchive != ("archived" == direct.optString("state"))) continue
        val run = find("commands", IntentFlow.field(direct, "current_command_id"))
        val status = flow.directActivity(direct, run, online, false)
        val spec = IntentFlow.spec(run)
        val prompt =
            if (spec != null && spec.has("user_prompt")) IntentFlow.field(spec, "user_prompt")
            else IntentFlow.field(spec, "prompt")
        sessionListCard(
            list,
            IntentFlow.field(direct, "reference"),
            flow.directTitle(direct),
            prompt,
            "Chat",
            status.label,
            status.color(),
            IntentFlow.field(direct, "root_command_id"),
            run,
            direct.optLong("created_unix_ms"),
            { directSession(direct) },
            infrastructureObservations.connections.chat(flow, direct, run, status.color()),
        )
        empty = false
    }
    if (empty) emptyList(list, "Keine Chats in dieser Ansicht.")
    pageNavigation({ this.sessionList() }, list)
}

internal fun MainActivity.sessionListCard(
    list: LinearLayout,
    reference: String,
    title: String?,
    preview: String,
    role: String,
    status: String?,
    color: Int,
    root: String,
    run: JSONObject?,
    created: Long,
    open: () -> Unit,
    runner: RunnerPresentation,
) {
    val tokens = TokenTotals.label(snapshot, "by_session", root)
    var activity = created
    if (run != null) {
        activity = max(activity, run.optLong("created_unix_ms"))
        val changes = snapshot!!.optJSONObject("session_activity_unix_ms")
        var nativeId = IntentFlow.field(run.optJSONObject("agent_progress"), "session_id")
        if (nativeId.isEmpty()) nativeId = "ses_factory_" + root.replace("-", "")
        if (changes != null) activity = max(activity, changes.optLong(nativeId))
    }
    val metadata: MutableList<String> = ArrayList<String>()
    val model = intentModel(IntentFlow.child(IntentFlow.spec(run), "profile"), "provider_id")
    val runnerName = intentRunnerLabel(IntentFlow.field(run, "runner_id"))
    metadata.add(runnerName + if (model.isEmpty()) "" else " · " + model)
    val card = WorkCardView(this)
    card.show(
        WorkCard(
            title.orEmpty(),
            reference,
            status.orEmpty(),
            color,
            runner = runner,
            explanation = status.orEmpty(),
            footer = metadata.joinToString(" · "),
            description =
                listOf(status.orEmpty(), preview, role, "Zuletzt aktiv " + date(activity))
                    .joinToString(" · "),
            tokens = tokens,
        ),
        open,
    )
    list.addView(card, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(10) })
    if (chatPreview && run != null)
        loadOverviewText(intentFlow(), run, MainActivity.OverviewTarget(card::preview))
}

internal fun MainActivity.rememberOverviewScroll() {
    if (overviewScrolls != null)
        for (i in overviewScrolls!!.indices) {
            val scroll = overviewScrolls!![i]
            if (scroll!!.isLaidOut()) overviewScrollY!![i] = scroll.getScrollY()
        }
}
