package dev.yoloforge.mobile

import android.net.Uri
import android.util.Log
import android.view.Gravity
import android.widget.LinearLayout
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.MainActivity.Companion.INTENT_GRILL_ME_CAPABILITY
import dev.yoloforge.mobile.MainActivity.Companion.INTENT_RUNNER_CAPABILITY
import dev.yoloforge.mobile.TranscriptAnchors.restore
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject

internal fun MainActivity.compose(
    ticket: JSONObject? = null,
    token: String? = null,
    direct: JSONObject? = null,
    source: String? = null,
    summary: String? = null,
    proposal: String? = null,
) {
    val queued = ticket != null && IntentFlow.state(ticket) != IntentState.Draft
    val back: () -> Unit = {
        when {
            direct != null -> directSession(direct)
            queued -> intentDetails(ticket)
            else -> showSection()
        }
    }
    val header =
        screen(
            if (ticket == null) "neuer Intent"
            else if (queued) "Intent bearbeiten" else "Entwurf bearbeiten",
            back,
            find("projects", if (ticket == null) projectId else ticket.optString("project_id")),
        )
    images.clear()
    promptFiles.clear()
    convertingDirect = if (direct == null) null else direct.optString("id")
    composeDirectAction = proposal
    convertingSource = source
    if (ticket != null) bindIntentTitle(screenHeading, ticket, true)
    editTicket = ticket
    editToken = token
    editFiles = if (ticket == null) null else ticket.optJSONArray("files")
    var draft: JSONObject? = null
    try {
        if (direct == null || summary == null) draft = vault.get(draftKey())
    } catch (e: Exception) {
        toast("Gespeicherter Entwurf nicht lesbar")
    }
    if (draft == null) draft = ticket
    promptFiles.addAll(
        records(if (draft != null && draft.has("files")) draft.optJSONArray("files") else editFiles)
    )
    if (draft != null && draft.optJSONArray("images") != null) {
        val saved = draft.optJSONArray("images")
        for (i in 0..<saved!!.length()) images.add(saved.optJSONObject(i))
    }
    dependencyChoices = emptyList()
    composeDependencies =
        (draft?.optJSONArray("depends_on") ?: ticket?.optJSONArray("depends_on"))?.let { ids ->
            List(ids.length()) { ids.getString(it) }
        }
    composeProjectKnowledge = IntentFlow.composerProjectKnowledge(draft)
    composeGrillMe =
        if (draft != null && draft.has("grill_me")) draft.optBoolean("grill_me") else null
    composeRunner =
        IntentFlow.field(
            if (draft != null && draft.has("requested_runner")) draft else ticket,
            "requested_runner",
        )
    composeModel = if (draft == null) null else draft.optJSONObject("implementer")
    composeReasoning = draft?.optJSONObject("reasoning") ?: ReasoningOptions.inherit()
    composeMcps = if (draft == null) null else draft.optJSONArray("local_mcps")
    composeOptionsChanged = draft != null && draft.has("implementer")
    page.setGravity(Gravity.BOTTOM)
    val preferences = DevicePreferences.read(this) ?: return
    val flow = intentFlow()
    prompt =
        IntentComposer(
            this,
            if (draft == null && summary != null) summary else IntentFlow.field(draft, "prompt"),
            images,
            promptFiles,
            queued,
            IntentSubmitMode.restore(queued, preferences.getString("intent-submit-mode", "")),
            ticket != null && !queued && draftDeleteAvailable(flow, ticket),
            if (online) null else "Keine Verbindung zur Factory.",
            object : IntentComposerEvents {
                override fun chooseDependencies() = loadDependencies(true)

                override fun removeDependency(id: String) {
                    composeDependencies = composeDependencies.orEmpty() - id
                    persistIntentDraft()
                }

                override fun chooseModel() {
                    chooseIntentOptions(true)
                }

                override fun chooseMcps() {
                    chooseIntentOptions(false)
                }

                override fun chooseRunner() {
                    chooseIntentRunner()
                }

                override fun toggleGrillMe() {
                    composeGrillMe = java.lang.Boolean.TRUE != composeGrillMe
                    persistIntentDraft()
                }

                override fun toggleProjectKnowledge() {
                    composeProjectKnowledge = !composeProjectKnowledge
                    persistIntentDraft()
                }

                override fun pickAttachment() {
                    this@compose.pickAttachment(11)
                }

                override fun pasteImage(uri: Uri) {
                    val target = prompt ?: return
                    pasteClipboardImage(
                        uri,
                        images,
                        preparing = target::preparingClipboard,
                        accept = { prompt === target },
                    ) {
                        updateIntentAttachments()
                        saveDraft()
                        prompt?.requestFocus()
                    }
                }

                override fun deleteDraft() {
                    this@compose.deleteDraft(flow, ticket!!)
                }

                override fun submit(mode: IntentSubmitMode) {
                    submitDraft(mode)
                }

                override fun modeChanged(mode: IntentSubmitMode) {
                    DevicePreferences.mode(this@compose, mode)
                }

                override fun draftChanged() {
                    persistIntentDraft()
                }
            },
            { image, remove -> previewImage(image, true, remove) },
        )
    refreshIntentComposerOptions()
    page.addView(prompt!!.body, LinearLayout.LayoutParams(-1, -2))
    surface.addView(
        prompt!!.actions,
        surface.indexOfChild(pageBody) + 1,
        LinearLayout.LayoutParams(-1, -2),
    )
    composing = true
    if (!composeDependencies.isNullOrEmpty()) loadDependencies(false)
    val pickedImage = documents.takeIntentAttachment()
    if (pickedImage != null) addImage(pickedImage)
}

internal fun MainActivity.refreshIntentComposerOptions() {
    if (prompt != null)
        prompt!!.configure(
            IntentComposerOptions(
                java.lang.Boolean.TRUE == composeGrillMe,
                composeProjectKnowledge,
                intentFlow().supports(INTENT_RUNNER_CAPABILITY) || !composeRunner.isEmpty(),
                intentRunnerLabel(composeRunner),
                composeDependencies.orEmpty().associateWith { id ->
                    dependencyChoices.firstOrNull { it.optString("id") == id }?.optString("key")
                        ?: id
                },
            )
        )
}

internal fun MainActivity.persistIntentDraft() {
    refreshIntentComposerOptions()
    try {
        saveDraft()
    } catch (e: Exception) {
        Log.w("YoloForge", "Intent draft save failed", e)
        toast("Entwurf konnte nicht gespeichert werden.")
    }
}

internal fun MainActivity.submitDraft(mode: IntentSubmitMode) {
    try {
        saveDraft()
        if (!compatibleIntentSnapshot(false)) {
            toast(IncompatibleServer().message)
            return
        }
        val runnerSelection = intentFlow().supports(INTENT_RUNNER_CAPABILITY)
        if (!runnerSelection && !composeRunner.isEmpty()) {
            toast(
                "Diese Factory unterstützt keine Runner-Auswahl für Intents. Factory aktualisieren oder Auto Runner wählen."
            )
            return
        }
        val interviewSelection = intentFlow().supports(INTENT_GRILL_ME_CAPABILITY)
        if (!interviewSelection && java.lang.Boolean.TRUE == composeGrillMe) {
            toast(
                "Diese Factory unterstützt Grill me nicht. Factory aktualisieren oder Grill me deaktivieren."
            )
            return
        }
        val value = prompt!!.text()
        ComposerPolicy.promptError(value, images, promptFiles)?.let {
            prompt!!.showError(it)
            return
        }
        if (vault.get("pending") != null) {
            deliveryNotice()
            return
        }
        val task =
            JSONObject()
                .put("request_id", UUID.randomUUID().toString())
                .put(
                    "id",
                    if (editTicket == null) JSONObject.NULL else editTicket!!.getString("id"),
                )
                .put(
                    "expected_revision",
                    if (editTicket == null) 0 else editTicket!!.getLong("revision"),
                )
                .put(
                    "project_id",
                    if (editTicket == null) projectId else editTicket!!.getString("project_id"),
                )
                .put("prompt", value)
                .put("images", ClipboardImages.wire(images))
        var body =
            JSONObject()
                .put("request_id", task.getString("request_id"))
                .put("task", task)
                .put("draft", mode.draft)
        if (runnerSelection && (editTicket != null || !composeRunner.isEmpty()))
            body.put(
                "runner_selection",
                JSONObject()
                    .put(
                        "runner_id",
                        if (composeRunner.isEmpty()) JSONObject.NULL else composeRunner,
                    ),
            )
        body.put("include_project_knowledge", composeProjectKnowledge)
        if (interviewSelection && composeGrillMe != null) body.put("grill_me", composeGrillMe)
        if (!promptFiles.isEmpty()) body.put("files", JSONArray(promptFiles))
        if (editToken != null && !editToken!!.isEmpty()) body.put("edit_token", editToken)
        saveDraft()
        var path = "/v1/tasks/submit"
        if (convertingDirect != null) {
            path = "/v1/directs/" + convertingDirect + "/finish/intent/" + convertingSource
            body.remove("request_id")
            body =
                JSONObject()
                    .put("request_id", task.getString("request_id"))
                    .put("message_id", composeDirectAction)
                    .put("submission", body)
                    .put("implementer", if (composeModel == null) JSONObject.NULL else composeModel)
                    .put("reasoning", composeReasoning)
                    .put("local_mcps", if (composeMcps == null) JSONObject.NULL else composeMcps)
        } else if (composeOptionsChanged || composeDependencies != null) {
            path = "/v1/tasks/submit-with-model"
            body =
                JSONObject()
                    .put("submission", body)
                    .put("implementer", if (composeModel == null) JSONObject.NULL else composeModel)
                    .put("reasoning", composeReasoning)
                    .put("local_mcps", if (composeMcps == null) JSONObject.NULL else composeMcps)
        }
        composeDependencies?.let {
            body.put("depends_on", JSONArray(it))
            if (!composeOptionsChanged && editTicket != null) body.remove("reasoning")
        }
        body.put("request_id", task.getString("request_id"))
        // Use the available selection. Optional catalog I/O never precedes durable
        // preparation; the unchanged Factory write still enforces access rights.
        val actionKey =
            composeDirectAction?.let { "direct-action/${api().base}/$convertingDirect/$it" }
        Outbox(vault).prepare(api(), "POST", path, body, null, mode.next, actionKey)
        retry("Der Intent wird gerade übermittelt.")
    } catch (e: Exception) {
        Log.w("YoloForge", "Intent submission failed", e)
        toast("Intent konnte nicht gespeichert werden.")
    }
}
