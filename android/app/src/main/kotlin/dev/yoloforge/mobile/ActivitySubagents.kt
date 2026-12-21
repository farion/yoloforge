package dev.yoloforge.mobile

import android.content.DialogInterface
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.Companion.previewableImage
import dev.yoloforge.mobile.OpenCodeTranscript
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.PromptDelivery.target
import java.util.Objects
import java.util.function.Consumer
import java.util.function.IntConsumer
import org.json.JSONException
import org.json.JSONObject

internal fun MainActivity.chooseSubagent(
    command: String,
    list: JSONObject,
    main: Runnable,
    childSelected: Boolean
) {
    val children: MutableList<JSONObject> = records(list.optJSONArray("entries"))
    val options: MutableList<String> = ArrayList<String>()
    options.add("main")
    for (child in children) options.add(child.optString("title", child.optString("session_id")))
    val next = list.optString("next_after", "")
    if (!next.isEmpty() && "null" != next) options.add("Weitere laden")
    val picker = ChoicePickerDialog(
        this,
        "Subagents",
        options,
        -1,
        true,
        null,
        IntConsumer { which ->
            if (which == 0) {
                if (childSelected) main.run()
                return@IntConsumer
            }
            if (which <= children.size) {
                val child = children.get(which - 1)
                subagentHistory(
                    command,
                    child.optString("session_id"),
                    child.optString("title"),
                    list,
                    main
                )
            } else readSubagentData(
                "/v1/commands/" + command + "/subagents?after=" + next,
                Consumer { page ->
                    chooseSubagent(
                        command,
                        page!!,
                        main,
                        childSelected
                    )
                },
                true
            )
        },
        "Schließen"
    )
    picker.setOnCancelListener(DialogInterface.OnCancelListener { dialog -> if (childSelected) main.run() })
    picker.show()
}

internal fun MainActivity.directReleaseBlocked(): String? {
    return if (!online) "Keine Verbindung zur Factory." else if (!IntentFlow(snapshot).supports(
            "project-releases-v1"
        )
    ) "Factory aktualisieren." else null
}

internal fun MainActivity.directRelease(direct: JSONObject) {
    val blocked = directReleaseBlocked()
    if (blocked != null) {
        toast(blocked)
        return
    }
    val project = direct.optString("project_id")
    readRelease(
        releasesPath(project),
        Consumer readRelease@{ data ->
            if (data!!.optBoolean("busy")) {
                toast(ProjectRelease.busyReason(data))
                return@readRelease
            }
            val runners: MutableList<JSONObject> = records(data.optJSONArray("runners"))
            val definition = runners.stream()
                .map<JSONObject> { runner ->
                    ProjectRelease.definition(runner)
                }.filter { obj -> Objects.nonNull(obj) }.findFirst()
                .orElse(null)
            if (definition == null) {
                toast("Kein erreichbarer Runner meldet eine gültige Release-Konfiguration.")
                return@readRelease
            }
            releaseEditor(
                project,
                definition,
                ProjectRelease.matchingRunners(runners, definition),
                Runnable { directSession(direct) })
        },
        Consumer { ignored -> message("Release-Daten konnten nicht geladen werden.") })
}

internal fun MainActivity.openDirectFollowUp(direct: JSONObject, command: String?, brief: String?) {
    selectProject(direct.optString("project_id"))
    compose(null, null, direct, command + "/without-changes", brief)
}

internal fun MainActivity.subagentHistory(
    command: String,
    child: String?,
    title: String,
    list: JSONObject,
    main: Runnable
) {
    conversationScreen(title, main, null)
    val messages = conversationTranscript()
    readSubagentPage(command, child, messages, 0)
    val footer = column()
    footer.setGravity(Gravity.END)
    surface!!.addView(footer)
    collectionAction(footer, "+ " + list.optInt("count") + " Subagents", Runnable {
        readSubagentData(
            "/v1/commands/" + command + "/subagents",
            Consumer { page -> chooseSubagent(command, page!!, main, true) },
            true
        )
    })
}

internal fun MainActivity.readSubagentPage(
    command: String,
    child: String?,
    target: LinearLayout,
    before: Long
) {
    val path =
        "/v1/commands/" + command + "/subagents/" + child + (if (before > 0) "?before=" + before else "")
    readSubagentData(path, Consumer { reply ->
        target.removeAllViews()
        val next = reply!!.optLong("next_before")
        if (next > 0 && (before == 0L || next < before)) button(
            target,
            "Ältere Einträge laden …",
            Runnable { readSubagentPage(command, child, target, next) })
        if (before > 0) {
            button(
                target,
                "Neueste Einträge anzeigen",
                Runnable { readSubagentPage(command, child, target, 0) })
        }
        val renderer = OpenCodeTranscript(
            target,
            null,
            HashSet<String>(),
            Consumer { descriptor -> this.previewArchiveImage(descriptor!!) },
            false,
            toolLinks(command),
            fileLinks(command)
        )
            .execution(find("commands", command))
        for (entry in records(reply.optJSONArray("entries"))) {
            val value = entry.optJSONObject("message")
            if (value != null) renderer.append(
                value,
                value.optString("id", command + "/" + entry.optLong("sequence")),
                mutableListOf<OpenCodeQuestion>()
            )
        }
        renderer.finish()
        for (asset in records(reply.optJSONArray("files"))) {
            val file = asset.optJSONObject("file")
            if (file == null) continue
            try {
                val descriptor =
                    JSONObject().put("status", "stored_blob").put("subagent_asset", true)
                        .put("command_id", asset.getString("root_command_id"))
                        .put("name", file.optString("name")).put("blob", file)
                button(
                    target,
                    "Anhang speichern: " + file.optString("name"),
                    Runnable { chooseArchiveFile(descriptor) })
                if (previewableImage(file)) archiveThumbnail(target, descriptor)
            } catch (invalid: JSONException) {
                Log.w("YoloForge", "Invalid subagent attachment metadata", invalid)
            }
        }
    }, true)
}

internal fun MainActivity.readSubagentData(
    path: String,
    render: Consumer<JSONObject>,
    showLoading: Boolean
) {
    val started = generation
    val retry = Runnable {
        if (generation == started && !isDestroyed()) readSubagentData(path, render, false)
    }
    if (!online) {
        connectionHandler.postDelayed(retry, 8000)
        return
    }
    if (showLoading) contentLoading("Subagent-Verlauf wird geladen.")
    background(MainActivity.Work execute@{
        try {
            val data = api().request("GET", path, null)
            ui(Runnable ui@{
                if (generation == started) {
                    loading(false)
                    render.accept(data)
                }
            })
        } catch (failure: Exception) {
            Log.w("YoloForge", "Subagent history read failed", failure)
            ui(Runnable ui@{
                if (generation == started) {
                    loading(false)
                    connectionHandler.postDelayed(retry, 8000)
                }
            })
        }
    })
}

internal fun MainActivity.setManual(root: String?, manual: Boolean) {
    try {
        write("/v1/commands/" + root + "/manual", newRequest().put("manual", manual))
    } catch (e: Exception) {
        toast("Übergabe konnte nicht angefordert werden.")
    }
}
