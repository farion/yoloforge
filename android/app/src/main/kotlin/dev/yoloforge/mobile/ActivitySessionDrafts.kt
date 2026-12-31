package dev.yoloforge.mobile

import android.util.Log
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.MainActivity.Companion.LOGGED_BLUE_PROMPT_COMMANDS
import dev.yoloforge.mobile.MainActivity.Companion.QUEUED_PROMPT
import dev.yoloforge.mobile.PromptDelivery.target
import dev.yoloforge.mobile.SessionEditor.DraftWriter
import org.json.JSONArray
import org.json.JSONObject

internal fun MainActivity.saveSessionDraft(
    key: String,
    text: String,
    images: List<JSONObject>,
    files: List<JSONObject>,
) {
    try {
        vault.put(
            key,
            if (text.isEmpty() && images.isEmpty() && files.isEmpty()) null
            else
                JSONObject()
                    .put("prompt", text)
                    .put("images", JSONArray(images))
                    .put("files", JSONArray(files)),
        )
    } catch (e: Exception) {
        Log.w("YoloForge", "Session draft save failed", e)
    }
}

internal fun MainActivity.sessionComposer(
    draftPath: String,
    path: String?,
    selection: PromptSelection?,
    blocked: String?,
): SessionEditor? {
    try {
        val key: String = sessionDraftKey(api().base, draftPath)
        val saved = vault.get(key)
        val attachments: MutableList<JSONObject> =
            records(if (saved == null) null else saved.optJSONArray("images"))
        val files: MutableList<JSONObject> =
            records(if (saved == null) null else saved.optJSONArray("files"))
        val state =
            SessionEditor(
                this,
                IntentFlow.field(saved, "prompt"),
                key,
                draftPath,
                path,
                attachments,
                files,
                DraftWriter { key, text, images, files ->
                    this.saveSessionDraft(key, text, images, files)
                },
                { editor -> this.pickSessionAttachment(editor) },
                { target, uri ->
                    try {
                        appendAttachment(uri, target.images, target.files)
                        target.update()
                        target.persist()
                    } catch (failure: Exception) {
                        toast(failure.message)
                    }
                },
                { image, remove -> previewImage(image, true, remove) },
                { intentFlow().supports("session-prompt-delivery-v1") },
            )
        surface.addView(
            state.container,
            surface.indexOfChild(pageBody) + 1,
            LinearLayout.LayoutParams(-1, -2),
        )
        state.selection = selection
        state.action(
            "Prompt senden",
            if (blocked == null) promptWriteBlocker(path) else blocked,
            false,
        )
        inlineDrafts.add(state.persist)
        state.sendDelivery = send@{ delivery ->
            if (!state.sendEnabled()) return@send
            if (state.answerAction != null) {
                state.answerAction!!()
                return@send
            }
            if (state.path == null) return@send
            if ("queue" != delivery && !intentFlow().supports("session-prompt-delivery-v1")) {
                toast(getString(R.string.prompt_delivery_unsupported))
                return@send
            }
            val value = state.text()
            if (value.trim { it <= ' ' }.isEmpty() && attachments.isEmpty() && files.isEmpty()) {
                toast("Text oder Anhang erforderlich")
                return@send
            }
            try {
                if (!Outbox.canEnqueue(vault.get("pending"), api().base, "POST", state.path!!)) {
                    deliveryNotice()
                    return@send
                }
                state.persist()
                val body: JSONObject =
                    newRequest()
                        .put("prompt", value)
                        .put("images", JSONArray(attachments))
                        .put("files", JSONArray(files))
                if (
                    (state.intentInput || state.path!!.endsWith(QUEUED_PROMPT)) &&
                        intentFlow().supports("session-prompt-delivery-v1")
                )
                    body.put("delivery", delivery)
                if (state.path!!.startsWith("/v1/directs/"))
                    body.put(
                        "selection",
                        if (state.selection == null) JSONObject.NULL else state.selection!!.get(),
                    )
                if (
                    state.path!!.endsWith(QUEUED_PROMPT) &&
                        !draftPath.startsWith("/v1/directs/") &&
                        IntentFlow(snapshot).supports("session-prompt-continuation-v1")
                )
                    body.put("allow_continuation", true)
                val target = target(state.path, delivery)
                if (target == null) {
                    toast(getString(R.string.prompt_delivery_unsupported))
                    return@send
                }
                if (
                    write("POST", target, body, draftPath) && draftPath.startsWith("/v1/directs/")
                ) {
                    state.delivered(state.key, body)
                }
                if (liveConversation != null) {
                    liveConversation!!.renderMessages()
                    if (
                        liveConversation!!.unifiedHistory == null ||
                            liveConversation!!.scroll.following
                    )
                        liveConversation!!.scrollToEnd()
                }
            } catch (failure: Exception) {
                toast("Prompt konnte nicht gesendet werden.")
            }
        }
        return state
    } catch (e: Exception) {
        Log.w("YoloForge", "Could not open session composer", e)
        toast("Prompt-Entwurf konnte nicht geöffnet werden.")
        return null
    }
}

internal fun MainActivity.bluePromptLog(command: String?): (() -> Unit)? {
    if (command == null || command.isEmpty()) return null
    return {
        if (LOGGED_BLUE_PROMPT_COMMANDS.add(command))
            Log.i(
                "YoloForge",
                "direct_start event=marker_blue client=android command=" +
                    command +
                    " at_ms=" +
                    System.currentTimeMillis(),
            )
    }
}
