package dev.yoloforge.mobile

import android.util.Log
import android.view.Gravity
import android.widget.LinearLayout
import dev.yoloforge.mobile.Api.HttpFailure
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.MainActivity.Companion.previewableImage
import dev.yoloforge.mobile.MainActivity.SentSessionPrompt
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.PromptDelivery.actions
import dev.yoloforge.mobile.PromptDelivery.canChange
import dev.yoloforge.mobile.PromptDelivery.target
import org.json.JSONArray
import org.json.JSONObject

internal fun MainActivity.showSentPrompt(
    transcript: LinearLayout,
    body: JSONObject,
    marker: Int,
    onBlue: (() -> Unit)?,
) {
    val delivery = promptDelivery(body.optString("request_id"))
    if (delivery != null && "cancelled" == delivery.optString("actual")) return
    val renderer = OpenCodeTranscript(transcript)
    renderer.onBluePromptRendered(onBlue)
    val images: MutableList<JSONObject> = ArrayList<JSONObject>()
    val names: MutableList<String> = ArrayList<String>()
    for (image in records(body.optJSONArray("images"))) {
        if (previewableImage(image) && !IntentFlow.field(image, "data").isEmpty()) images.add(image)
        else names.add(image.optString("name"))
    }
    for (file in records(body.optJSONArray("files"))) names.add(file.optString("name"))
    var blocker: String? = null
    if (
        delivery != null &&
            !actions(delivery.optString("actual")).isEmpty() &&
            canChange(
                delivery.optString("actual"),
                delivery.optBoolean("pending"),
                delivery.optString("operation_id"),
                delivery.optString("prompt_request_id"),
            )
    )
        blocker = sessionWriteBlocker()
    val command = delivery?.let { find("commands", it.optString("command_id")) }
    val implementation =
        command?.optJSONObject("agent_spec")?.let {
            it.optString("role") in listOf("", "implementer") && !it.optBoolean("discussion")
        } == true
    val content =
        SubmittedPromptContent.create(
            images,
            names,
            delivery,
            blocker,
            implementation,
            deliveryFeedback,
        )
    renderer.submittedPrompt(
        body.optString("prompt"),
        marker,
        content,
        { index -> previewImage(images.get(index), true) },
        { action -> changePromptDelivery(delivery, action) },
    )
    renderer.finish()
}

internal fun MainActivity.promptDelivery(request: String): JSONObject? {
    if (request.isEmpty()) return null
    for (state in records(array("prompt_deliveries"))) if (
        request == state.optString("prompt_request_id")
    )
        return state
    return null
}

internal fun MainActivity.changePromptDelivery(state: JSONObject?, action: String) {
    if (state == null) return
    val prompt = state.getString("prompt_request_id")
    val previous = deliveryFeedback[prompt]
    val body =
        newRequest()
            .put("command_id", state.optString("command_id"))
            .put("prompt_request_id", prompt)
            .put("delivery", action)
    if (previous != null && previous.phase != DeliveryPhase.Failed) return
    val pending =
        if (previous == null) null
        else
            runCatching { vault.get("pending") }
                .getOrElse {
                    return
                }
    val retained =
        previous?.takeIf { pending?.optJSONObject("body")?.optString("request_id") == it.operation }
    if (retained != null) body.put("request_id", retained.operation)
    if (
        !deliveryFeedback.begin(
            prompt,
            DeliveryAttempt(state.optString("operation_id"), body.getString("request_id"), action),
        )
    )
        return
    try {
        val command = requireNotNull(find("commands", state.optString("command_id")))
        check(compatibleIntentSnapshot(false))
        if (retained != null) {
            check(!deliveryInFlight && pending?.optString("base") == api().base)
            retry(null)
        } else {
            val path = "/v1/commands/${IntentFlow.root(command)}/prompt-delivery"
            val client = api()
            // The vault commits synchronously. Keep that work off the click frame.
            durableWork {
                try {
                    Outbox(vault).prepare(client, path, body)
                    ui { retry(null) }
                } catch (failure: Exception) {
                    ui { deliveryFeedback.update(body, DeliveryPhase.Failed) }
                }
            }
        }
    } catch (failure: Exception) {
        deliveryFeedback.update(body, DeliveryPhase.Failed)
    }
}

internal fun MainActivity.sessionWriteBlocker(): String? {
    if (deliveryInFlight) return "Der vorherige Auftrag wird gerade übermittelt."
    try {
        if (vault.get("pending") != null)
            return "Der vorherige Auftrag wartet auf Bestätigung der Factory."
    } catch (failure: Exception) {
        return "Der gespeicherte Auftrag kann nicht gelesen werden."
    }
    return null
}

internal fun MainActivity.promptWriteBlocker(path: String?): String? =
    if (path != null && Outbox.canEnqueue(vault.get("pending"), api().base, "POST", path)) null
    else sessionWriteBlocker()

internal fun MainActivity.rememberSentPrompt(
    command: String,
    draftKey: String?,
    sent: JSONObject,
    queued: Boolean,
) {
    val message =
        if (queued) "msg_factory_queue_" + sent.optString("request_id").replace("-", "")
        else "msg_factory_" + command.replace("-", "")
    sentSessionPrompts.put(message, SentSessionPrompt(command, draftKey, sent))
}

internal fun MainActivity.inlineQuestion(question: JSONObject, target: LinearLayout) {
    val external = question.optJSONObject("external")
    val payload = IntentFlow.child(external, "payload")
    if (payload == null) return
    val fields = LinearLayout(this)
    fields.setOrientation(LinearLayout.VERTICAL)
    fields.setPadding(dp(12), dp(10), dp(12), dp(10))
    fields.setBackground(FactoryStyle.fill(this, FactoryStyle.CELL, 6))
    addControl(target, fields, true)
    val intent = ChatIntent.from(question)
    if (intent != null) {
        if (!intent.title.isEmpty()) sectionLabel(fields, intent.title)
        if (!intent.prompt.isEmpty())
            collectionContent(fields, listOf(intent.prompt)) { IntentLiteralScreen(intent.prompt) }
        if (!intent.ticket.isEmpty()) {
            collectionAction(fields, getString(intent.savedLabel())) {
                val ticket = find("tickets", intent.ticket)
                if (ticket != null) openIntentCard(ticket)
                else
                    selectedContext(
                        intent.ticket,
                        null,
                        {
                            val loaded = find("tickets", intent.ticket)
                            if (loaded != null) openIntentCard(loaded)
                        },
                    )
            }
            return
        }
    }
    sectionLabel(fields, payload.optString("title", payload.optString("action", "Rückfrage")))
    val description = OpenCodeQuestion.description(payload)
    if (!description.isEmpty())
        collectionContent(fields, listOf(description)) { IntentLiteralScreen(description) }
    val note = IntentFlow.field(question, "orchestration_note")
    if (!note.isEmpty())
        collectionContent(fields, listOf(note)) { IntentLiteralScreen(note, FactoryStyle.MUTED) }
    if (!OpenCodeQuestion.isOpen(question)) {
        val queued = IntentFlow.answerQueued(question)
        val unknown = "unknown" == question.optString("state")
        val hint =
            if (queued) "Antwort gespeichert – wartet auf OpenCode"
            else if (unknown) "OpenCode hat den Empfang der gespeicherten Antwort nicht bestätigt."
            else "Diese Frage wurde bereits beantwortet oder geschlossen."
        collectionContent(fields, listOf(hint)) {
            IntentLiteralScreen(hint, if (unknown) FactoryStyle.AMBER else FactoryStyle.MUTED)
        }
        return
    }
    if ("permission" == external!!.optString("kind")) {
        val resources = payload.optJSONArray("resources")
        if (resources != null)
            for (i in 0..<resources.length()) {
                val resource = resources.optString(i)
                collectionContent(fields, listOf(resource)) { IntentLiteralScreen(resource) }
            }
        for (decision in mutableListOf<String>("once", "reject")) {
            val label =
                if (decision == "once")
                    if (intent == null) "Einmal erlauben" else getString(intent.action())
                else "Ablehnen"
            collectionAction(fields, label) { permission(question, decision) }
        }
        return
    }
    val schema = payload.optJSONArray("fields")
    if (schema == null) return
    try {
        val key = answerDraftKey(question)
        val stored = vault.get(key)
        val wrapped =
            stored != null &&
                stored.optInt("version") == 1 &&
                stored.optJSONObject("fields") != null
        val pictures: MutableList<JSONObject> =
            records(if (wrapped) stored.optJSONArray("images") else null)
        val editor =
            FormEditor(
                this,
                fields,
                schema,
                if (wrapped) stored.optJSONObject("fields") else stored,
            )
        val persist: () -> Unit = {
            try {
                vault.put(
                    key,
                    JSONObject()
                        .put("version", 1)
                        .put("fields", editor.draft())
                        .put("images", JSONArray(pictures)),
                )
            } catch (e: Exception) {
                Log.w("YoloForge", "Question draft save failed", e)
            }
        }
        inlineDrafts.add(persist)
        val preview = column()
        fields.addView(preview)
        val actions = LinearLayout(this)
        actions.setGravity(Gravity.END or Gravity.CENTER_VERTICAL)
        fields.addView(actions)
        renderQuestionImages(preview, pictures, false, persist)
        if (questionImagesSupported(question))
            iconButton(actions, R.drawable.ic_paperclip, "Bilder hinzufügen") {
                pickQuestionImage { uri ->
                    if (!fields.isAttachedToWindow()) return@pickQuestionImage
                    try {
                        appendImage(uri, pictures)
                        persist()
                        renderQuestionImages(preview, pictures, false, persist)
                    } catch (failure: Exception) {
                        toast(failure.message)
                    }
                }
            }
        collectionContent(actions, listOf("Antwort senden")) {
                CollectionAction("Antwort senden") {
                    try {
                        persist()
                        sendAnswer(question, editor.answer(), pictures)
                    } catch (e: Exception) {
                        toast(e.message)
                    }
                }
            }
            .layoutParams = LinearLayout.LayoutParams(0, -2, 1f)
    } catch (e: Exception) {
        Log.w("YoloForge", "Inline question could not be opened", e)
        toast("Rückfrage konnte nicht geöffnet werden.")
    }
}

internal fun MainActivity.commandProject(command: JSONObject?): JSONObject? {
    val stream = find("streams", IntentFlow.field(command, "stream_id"))
    return find("projects", IntentFlow.field(stream, "project_id"))
}

internal fun MainActivity.archive(
    id: String?,
    after: Long,
    revision: Long?,
    back: (() -> Unit)? = { this.showSection() },
) {
    val header = screen("Archiv", back, commandProject(find("commands", id)))
    archiveCommand = id
    archiveAfter = after
    archiveRevision = revision
    val actions = iconButton(header, R.drawable.ic_dots_three, "OpenCode-Aktionen", null)
    OverflowMenu.bind(actions) { menu ->
        val blocked = "Der archivierte OpenCode-Verlauf ist schreibgeschützt."
        menu.action("Modell ändern", 0, blocked) {}
        menu.action("MCPs ändern", 0, blocked) {}
    }
    contentLoading(
        if (revision != null) "Die Archivseite wird gerade geladen."
        else "Das Archiv wird gerade geladen."
    )
    val started = generation
    background {
        val result =
            api()
                .request(
                    "GET",
                    "/v1/commands/" +
                        id +
                        "/archive?after=" +
                        after +
                        (if (revision == null) "" else "&through_revision=" + revision),
                    null,
                )
        val state = result.optJSONObject("status")
        val frozen =
            if (revision == null) (if (state == null) 0 else state.optLong("revision"))
            else revision
        val entries = result.getJSONArray("entries")
        val next = result.getLong("next_after")
        if (entries.length() > 0 && next <= after)
            throw Exception("Archivcursor ist nicht fortgeschritten")
        var supplements: JSONArray
        try {
            supplements =
                api()
                    .request(
                        "GET",
                        "/v1/commands/" + id + "/files?through_revision=" + frozen,
                        null,
                    )
                    .getJSONArray("files")
        } catch (error: HttpFailure) {
            if (error.status != 404) throw error
            supplements = JSONArray()
        }
        if (supplements.length() > 16) throw Exception("Ungueltiger Archivdateiindex")
        val blobs = supplements
        ui {
            if (generation != started) return@ui
            archiveRevision = frozen
            message(
                "Archivstand " +
                    frozen +
                    (if (state != null && state.optBoolean("final_scan_complete"))
                        " · Scan abgeschlossen"
                    else " · noch unvollstaendig")
            )
            val termination = result.optJSONObject("termination")
            if (termination != null && termination.optBoolean("archive_may_be_incomplete"))
                text("Die Runtime wurde mit moeglicherweise unvollstaendigem Archiv beendet.")
            for (i in 0..<entries.length()) {
                val entry = entries.optJSONObject(i)
                if (entry == null) continue
                val msg = entry.optJSONObject("message")
                if (msg == null) continue
                text(
                    "Nachricht " +
                        msg.optString("id") +
                        " · Revision " +
                        entry.optLong("sample_revision")
                )
                try {
                    text(ArchiveContent.render(msg))
                    for (attachment in ArchiveContent.files(msg)) {
                        val label = attachment.optString("name", "Anhang")
                        if ("captured" != attachment.optString("status")) {
                            text(label + " · nicht verfuegbar")
                            continue
                        }
                        button("Anhang speichern: " + label) { chooseArchiveFile(attachment) }
                        if (previewableImage(attachment)) archiveThumbnail(page, attachment)
                    }
                } catch (e: Exception) {
                    text("Archivinhalt ungueltig: " + e.message)
                }
                for (j in 0..<blobs.length()) {
                    val blob = blobs.optJSONObject(j)
                    if (blob == null || blob.optString("message_id") != msg.optString("id"))
                        continue
                    try {
                        val descriptor =
                            JSONObject()
                                .put("status", "stored_blob")
                                .put("command_id", id)
                                .put("name", blob.optString("name"))
                                .put("blob", blob)
                        button(
                            "Archivdatei speichern: " +
                                blob.optString("name") +
                                " (" +
                                blob.optLong("bytes") +
                                " Bytes)"
                        ) {
                            chooseArchiveFile(descriptor)
                        }
                        if (previewableImage(blob)) archiveThumbnail(page, descriptor)
                    } catch (e: Exception) {
                        text("Ungueltiger Dateiindex")
                    }
                }
            }
            if (entries.length() == 0) text("Ende des Archivs")
            else button("Naechste Seite") { archive(id, next, frozen, back) }
            if (after > 0) button("Zum Anfang") { archive(id, 0, frozen, back) }
            button("Neuen Archivstand laden") { archive(id, 0, null, back) }
        }
    }
}
