package dev.yoloforge.mobile

import android.text.SpannableString
import android.text.Spanned
import android.text.style.ImageSpan
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.Space
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.ImageAttachments.thumbnail
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.OpenCodeTranscript
import dev.yoloforge.mobile.PromptDelivery.target
import dev.yoloforge.mobile.PromptDeliveryNotices.changed
import java.util.Locale
import java.util.UUID
import java.util.concurrent.Callable
import java.util.stream.Collectors
import kotlin.math.max
import org.json.JSONObject

internal fun MainActivity.intentIntegrationData(owner: JSONObject?): JSONObject? {
    val context = IntentFlow.child(snapshot, "_intent_context")
    return if (owner != null && IntentFlow.field(
            owner,
            "id"
        ) == IntentFlow.field(IntentFlow.child(context, "intent"), "id")
    )
        IntentFlow.child(context, "integration")
    else
        null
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
    enabled: Boolean
) {
    val label = name.orEmpty() + ": " + if (enabled) "Aktiviert" else "Deaktiviert"
    collectionContent(target, listOf(label)) { TranscriptDetailToggle(name.orEmpty(), enabled) }
}

internal fun MainActivity.promptImageThumbnails(
    target: LinearLayout,
    images: MutableList<JSONObject>,
    inset: Boolean,
    changed: Runnable? = null
) {
    if (images.isEmpty()) return
    val strip = HorizontalScrollView(this)
    if (inset) OpenCodeTranscript.Companion.insetLog(strip)
    val tiles = LinearLayout(this)
    strip.addView(tiles)
    val size = dp(80)
    for (image in images) {
        val tile = thumbnail(
            this, image, Callable { promptImageBytes(image) },
            Runnable {
                previewImage(image, true, if (changed == null) null else Runnable {
                    images.remove(image)
                    changed.run()
                })
            })
        val params = LinearLayout.LayoutParams(size, size)
        params.setMarginEnd(dp(8))
        tiles.addView(tile, params)
    }
    if (inset) addControl(target, strip, true)
    else target.addView(strip, LinearLayout.LayoutParams(-1, -2))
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
    for (closure in records(array("session_closures"))) if (sessionRoot(command) == closure.optString(
            "root_command_id"
        )
    ) return true
    for (direct in records(array("directs"))) if (command.optString("id") == direct.optString("current_command_id")) return "archived" == direct.optString(
        "state"
    )
    return false
}

internal fun MainActivity.createDirect() {
    if (!online || projectId == null) return
    try {
        write(
            "/v1/directs",
            JSONObject().put("request_id", UUID.randomUUID().toString())
                .put("project_id", projectId)
        )
    } catch (e: Exception) {
        toast("Chat konnte nicht angelegt werden.")
    }
}

internal fun MainActivity.sessionList() {
    if (showEmptyProjectPage()) return
    section = Section.SESSIONS
    if (!scopedView(
            "sessions",
            "",
            "directs",
            sessionArchive,
            "active",
            Runnable { this.sessionList() })
    ) return
    sectionScreen("Chats")
    val project = find("projects", projectId)
    if (project == null) {
        collectionContent(labels = listOf("Wähle im Menü ein Projekt aus.")) { CollectionMessage("Wähle im Menü ein Projekt aus.") }
        return
    }
    val directs: MutableList<JSONObject> = records(array("directs")).stream()
        .filter { d ->
            projectId == d!!.optString("project_id") && !d.optBoolean(
                "release_agent"
            )
        }.collect(Collectors.toList())
    val flow = IntentFlow(snapshot)
    val counts = snapshot!!.optJSONObject("_direct_counts")
    collectionContent(labels = listOf("Offen", "Archiviert")) {
        CollectionFilters(listOf("Offen", "Archiviert").mapIndexed { index, title ->
            CollectionTab(title, counts?.optInt(if (index == 1) "archive" else "active", -1) ?: -1)
        }, if (sessionArchive) 1 else 0, { index ->
            sessionArchive = index == 1
            sessionList()
        })
    }
    val list = LinearLayout(this)
    list.setOrientation(LinearLayout.VERTICAL)
    page!!.addView(list)
    var empty = true
    for (direct in directs) {
        if (sessionArchive != ("archived" == direct.optString("state"))) continue
        val run = find("commands", IntentFlow.field(direct, "current_command_id"))
        val status = flow.directActivity(direct, run, online, false, false)
        val spec = IntentFlow.spec(run)
        val prompt = if (spec != null && spec.has("user_prompt")) IntentFlow.field(
            spec,
            "user_prompt"
        ) else IntentFlow.field(spec, "prompt")
        sessionListCard(
            list,
            IntentFlow.field(direct, "reference"),
            flow.directTitle(direct),
            prompt,
            "Chat",
            status.label(),
            status.color(),
            IntentFlow.field(direct, "root_command_id"),
            run,
            direct.optLong("created_unix_ms"),
            Runnable { directSession(direct) })
        empty = false
    }
    if (empty) emptyList(list, "Keine Chats in dieser Ansicht.")
    pageNavigation(Runnable { this.sessionList() })
}

internal fun MainActivity.sessionListCard(
    list: LinearLayout, reference: String, title: String?, preview: String, role: String,
    status: String?, color: Int, root: String, run: JSONObject?, created: Long, open: Runnable
) {
    val usage = snapshot!!.optJSONObject("token_totals")
    val tokensBySession = IntentFlow.child(usage, "by_session")
    val tokens = if (tokensBySession == null) 0 else tokensBySession.optLong(root)
    var activity = created
    if (run != null) {
        activity = max(activity, run.optLong("created_unix_ms"))
        val changes = snapshot!!.optJSONObject("session_activity_unix_ms")
        var nativeId = IntentFlow.field(run.optJSONObject("agent_progress"), "session_id")
        if (nativeId.isEmpty()) nativeId = "ses_factory_" + root.replace("-", "")
        if (changes != null) activity = max(activity, changes.optLong(nativeId))
    }
    val metadata: MutableList<String> = ArrayList<String>()
    if (!role.isEmpty()) metadata.add(role)
    if (activity > 0) metadata.add("Zuletzt aktiv " + date(activity))
    if (tokens > 0) metadata.add(String.format(Locale.GERMANY, "%,d", tokens) + " Tks")
    val card = WorkCardView(this)
    card.show(WorkCard(title.orEmpty(), reference, status.orEmpty(), color,
        preview = IntentFlow.listPreview(preview).orEmpty(), metadata = metadata.joinToString(" · ")), open::run)
    list.addView(card, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(10) })
}

internal fun MainActivity.rememberOverviewScroll() {
    if (overviewScrolls != null) for (i in overviewScrolls!!.indices) {
        val scroll = overviewScrolls!![i]
        if (scroll!!.isLaidOut()) overviewScrollY!![i] = scroll!!.getScrollY()
    }
}
