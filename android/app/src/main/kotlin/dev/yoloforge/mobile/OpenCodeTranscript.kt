package dev.yoloforge.mobile

import android.view.View
import android.widget.LinearLayout
import androidx.core.view.isNotEmpty
import dev.yoloforge.mobile.FactoryStyle.AMBER
import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.CELL
import dev.yoloforge.mobile.FactoryStyle.MUTED
import dev.yoloforge.mobile.FactoryStyle.PETROL
import dev.yoloforge.mobile.FactoryStyle.TEXT
import dev.yoloforge.mobile.TranscriptNativeProjection.string
import org.json.JSONArray
import org.json.JSONObject

/** Read-only transcript orchestration. Archive content never loads URLs automatically. */
internal class OpenCodeTranscript(
    private val rows: LinearLayout,
    private val spec: JSONObject? = null,
    private val expanded: MutableSet<String> = HashSet(),
    private val preview: ((JSONObject) -> Unit)? = null,
    private val projectedScripts: Boolean = false,
    private val toolDialog: ((ToolKey, Activity) -> Unit)? = null,
    private val fileDialog: ((String) -> Unit)? = null,
    private val modelAccesses: JSONArray? = null,
    private val mcpChoices: JSONArray? = null,
) {
    private val context = rows.context
    private var messageKey = ""
    private var files = emptyList<JSONObject>()
    private var blockOrdinal = 0
    private val document = (rows as? TranscriptRows)?.takeIf { it.collecting }
    private var answerFooter: FooterSlot? = null
    private var turnFooter: FooterSlot? = null
    private val transientNotices = ArrayList<() -> Unit>()
    private var thinking = false
    private var executionEnded = false
    private var activityTurn = ActivityTurn()
    private val backgroundShells = TranscriptBackgroundShells()
    private val activities = ArrayList<Activity>()
    private var bluePromptRendered: (() -> Unit)? = null

    class ActivityTurn : TranscriptActivityTurn()

    data class Activity(
        val kind: String,
        val value: JSONObject,
        val command: String,
        val output: String?,
        val key: String,
        val toolKey: ToolKey?,
        private val turn: ActivityTurn? = null,
        val background: TranscriptBackgroundShells.Task? = null,
    ) {
        fun turn(): ActivityTurn? = background?.lifetime ?: turn

        fun isBackground(): Boolean =
            background != null ||
                (kind == "command" &&
                    value.optString("type", value.optString("role")) == "synthetic")

        fun attribute(name: String): String? {
            val text =
                value.optString("text").ifEmpty {
                    TranscriptNativeProjection.nativeParts(value)
                        ?.optJSONObject(0)
                        ?.optString("text")
                        .orEmpty()
                }
            return Regex("""\b${Regex.escape(name)}=(["'])(.*?)\1""")
                .find(text.substringBefore("command="))
                ?.groupValues
                ?.get(2)
        }

        fun status(): String {
            background?.result?.let {
                return it.status()
            }
            if (
                value.optString("type", value.optString("role")) == "synthetic" && kind == "command"
            ) {
                return if (
                    attribute("state") in listOf("failed", "error", "cancelled", "interrupted")
                )
                    "failed"
                else "completed"
            }
            return ProjectAutomation.toolStatus(value)
        }

        fun running(): Boolean {
            if (background != null) return background.running()
            val active =
                (output == null || value.optString("type", value.optString("role")) == "shell") &&
                    ProjectAutomation.toolRunning(value)
            if (
                TranscriptToolHeading.shell(TranscriptToolHeading.name(value)) ||
                    value.optString("type", value.optString("role")) == "shell"
            )
                return active
            return turn?.running(active) ?: active
        }
    }

    data class ToolKey(val message: String, val index: Int, val id: String)

    data class ToolHeading(
        val name: String,
        val text: String,
        val argumentKey: String,
        val showRawInput: Boolean,
    )

    data class PreviewLine(val text: CharSequence, val color: Int, val active: Boolean)

    fun execution(command: JSONObject?): OpenCodeTranscript {
        executionEnded = TranscriptNativeProjection.executionFinished(command)
        if (executionEnded) {
            activityTurn.complete()
        }
        return this
    }

    private fun nextActivityTurn(): ActivityTurn =
        ActivityTurn().also { if (executionEnded) it.complete() }

    private fun addActivity(activity: Activity) {
        if (
            activity.value.optString("type", activity.value.optString("role")) == "synthetic" &&
                activity.kind == "command" &&
                backgroundShells.complete(activity)
        )
            return
        activities.add(
            Activity(
                activity.kind,
                activity.value,
                activity.command,
                activity.output,
                activity.key,
                activity.toolKey,
                activityTurn,
                backgroundShells.launch(activity.value),
            )
        )
    }

    fun onBluePromptRendered(callback: (() -> Unit)?) {
        bluePromptRendered = callback
    }

    fun append(
        message: JSONObject,
        key: String = message.optString("id"),
        forms: List<OpenCodeQuestion> = emptyList(),
        prompt: TranscriptPrompt.Metadata? = null,
        action: DirectAction? = null,
        openAction: (() -> Unit)? = null,
        releaseDeferred: Boolean = false,
        deferRelease: (() -> Unit)? = null,
        archiveChat: (() -> Unit)? = null,
        followUp: ((DirectAction.Offer) -> TranscriptActionView?)? = null,
    ) {
        val role = message.optString("type", message.optString("role"))
        if (TranscriptNoticeProjection.recovered(message)) {
            transientNotices.forEach { it() }
            transientNotices.clear()
        }
        if (role == "user" && TranscriptSubagentResult.parse(message) == null) {
            flushTools()
            turnFooter = null
            activityTurn.complete()
            activityTurn = nextActivityTurn()
        }
        val completed = TranscriptNativeProjection.activityTurnComplete(message)
        if (completed) activityTurn.complete()
        files =
            if (preview == null) emptyList()
            else
                (document?.files(message) ?: transcriptFiles(message)).filter {
                    context is MainActivity || MainActivity.previewableImage(it)
                }
        appendMessage(message, key, forms, prompt, followUp)
        if (completed) {
            flushTools()
            activityTurn = nextActivityTurn()
        }
        bluePromptRendered = null
        if (action?.kind == DirectAction.Kind.RELEASE) {
            flushTools()
            if (releaseDeferred) {
                addLogBlock(TranscriptActionView(context, "Chat archivieren", archiveChat, false))
            } else {
                addLogBlock(
                    TranscriptActionView(
                        context,
                        "Release vorbereiten",
                        openAction,
                        action.consumeOnOpen(),
                    )
                )
                addLogBlock(
                    TranscriptActionView(context, "Ich release später", deferRelease, false)
                )
            }
        }
        val openPreview = preview ?: return
        for (file in files) {
            flushTools()
            block(message to file.optString("name"), inset = LOG_INSET_DP) {
                if (MainActivity.previewableImage(file))
                    ImageAttachments.archiveThumbnail(context, file, openPreview)
                else
                    ConversationActionView(context, link = true).apply {
                        show(
                            "Anhang speichern: ${file.optString("name")}",
                            null,
                            action = { (context as MainActivity).chooseArchiveFile(file) },
                        )
                    }
            }
        }
    }

    private fun appendMessage(
        message: JSONObject,
        key: String,
        forms: List<OpenCodeQuestion>,
        prompt: TranscriptPrompt.Metadata?,
        followUp: ((DirectAction.Offer) -> TranscriptActionView?)?,
    ) {
        thinking = false
        messageKey = key
        blockOrdinal = 0
        val role = message.optString("type", message.optString("role", message.optString("kind")))
        var text = string(message, "text")
        val subagent = TranscriptSubagentResult.parse(message)
        if (subagent != null) {
            flushTools()
            block(subagent) { TranscriptPanelView.subagent(context, subagent, fileDialog) }
            return
        }
        if (role == "idle") {
            flushTools()
            if (TranscriptFooterProjection.turnOutcome(message) != null) {
                if (!TranscriptNoticeProjection.isInterruption(message.opt("error"))) {
                    val target = turnFooter ?: footerSlot("")
                    target.markOutcome(TranscriptFooterProjection.turnOutcome(message))
                }
                message
                    .opt("error")
                    ?.takeUnless { it == JSONObject.NULL }
                    ?.let { failure(it, R.string.open_code_turn_failed) }
            } else literal(message)
            turnFooter = null
            return
        }
        // A bounded excerpt has only kind/text, not the native status fields.
        if (role == "compaction" && (!message.isNull("type") || !message.isNull("role"))) {
            flushTools()
            block(message) {
                TranscriptPanelView.compaction(
                    context,
                    TranscriptCompaction.project(message),
                    fileDialog,
                )
            }
            return
        }
        if (role == "factory_publication") {
            val outcome = string(message.optJSONObject("publication"), "outcome")
            val status =
                when (outcome) {
                    "local",
                    "managed" -> "Änderungen übernommen"
                    "blocked" -> "Übernahme blockiert"
                    "not_published" -> "Änderungen nicht übernommen"
                    else -> ""
                }
            if (status.isNotEmpty()) {
                flushTools()
                val footer = answerFooter
                if (footer != null && outcome != "blocked") footer.append(" · $status")
                else addLogBlock(mono(status, if (outcome == "blocked") AMBER else MUTED))
            }
            return
        }
        val parts = TranscriptNativeProjection.nativeParts(message)
        val command = commandActivity(message, key)
        if (command != null) {
            addActivity(command)
            return
        }
        if (role == "user") {
            val feedback = followUp?.invoke(DirectAction.Offer("factory-result:$key", ""))
            appendUser(message, text, parts, prompt, feedback != null)
            if (feedback != null) addLogBlock(feedback)
            return
        }
        val modelSwitch = TranscriptNativeProjection.modelSwitch(message, modelAccesses)
        if (modelSwitch != null) {
            flushTools()
            addLogBlock(
                mono(context.getString(R.string.open_code_model_switched, modelSwitch), MUTED)
            )
            return
        }
        val emptyModel = TranscriptNativeProjection.emptyAssistantModel(message)
        if (emptyModel != null) {
            flushTools()
            addLogBlock(
                mono(context.getString(R.string.open_code_empty_assistant, emptyModel), MUTED)
            )
            return
        }
        if (message.optBoolean("truncated") && !text.endsWith("…")) text += "…"
        val finish = string(message, "finish")
        val decisionReply =
            role == "assistant" &&
                message.isNull("error") &&
                (finish.isEmpty() || finish == "stop") &&
                spec != null
        val orchestratorReply =
            decisionReply &&
                spec.optBoolean("manual_turn") == false &&
                IntentFlow.orchestratorRole(string(spec, "role"))
        val content = string(message, "content")
        val reviewer = decisionReply && string(spec, "role") == "reviewer"
        val review = if (reviewer) TranscriptReviewDecision.fromMessage(message) else null
        val offers = if (followUp == null) emptyList() else DirectAction.offers(message, key)
        var offerIndex = 0
        fun reply(source: String, previous: Boolean) {
            val blocks = DirectAction.blocks(source)
            var prior = previous
            for (block in blocks.actions) {
                renderReply(block.brief, orchestratorReply, review, prior, reviewer)
                prior = true
                if (block.kind == DirectAction.Kind.FOLLOW_UP) {
                    offers
                        .getOrNull(offerIndex++)
                        ?.let { followUp?.invoke(it) }
                        ?.let {
                            flushTools()
                            addLogBlock(it)
                        }
                }
            }
            if (blocks.tail.isNotBlank())
                renderReply(blocks.tail, orchestratorReply, review, prior, reviewer)
        }
        var answered = TextPolicy.trim(text).isNotEmpty()
        if (answered) reply(text, false)
        if (TextPolicy.trim(content).isNotEmpty() && content != text) {
            reply(content, answered)
            answered = true
        }
        var onlyEmptyText = true
        if (parts != null)
            for (index in 0 until parts.length()) {
                val part = parts.optJSONObject(index)
                if (TranscriptNativeProjection.emptyTextPart(part)) continue
                onlyEmptyText = false
                if (part == null) {
                    flushTools()
                    addLogBlock(mono(parts.opt(index).toString(), MUTED))
                    continue
                }
                when (part.optString("type")) {
                    "tool",
                    "tool-call",
                    "tool_call",
                    "tool-result",
                    "tool_result" -> {
                        thinking = false
                        if (
                            projectedScripts && ProjectAutomation.scriptCommand(part).isNotEmpty()
                        ) {
                            flushTools()
                            continue
                        }
                        if (TranscriptToolHeading.name(part) == "subagent") {
                            flushTools()
                            val activity = toolActivity(part, key, index)
                            block(part) {
                                TranscriptPanelView.subagentStart(
                                    context,
                                    activity,
                                    toolDialog?.let { callback ->
                                        { callback(requireNotNull(activity.toolKey), activity) }
                                    },
                                )
                            }
                        } else addActivity(toolActivity(part, key, index))
                        val question = OpenCodeQuestion.archivedText(part)
                        if (
                            question.isNotEmpty() &&
                                OpenCodeQuestion.presentationPrompts(part).isEmpty() &&
                                forms.none { it.matchesPart(part) }
                        ) {
                            flushTools()
                            markdown(question)
                        }
                    }
                    "text" -> {
                        val body = string(part, "text")
                        if (TextPolicy.trim(body).isNotEmpty() && body != text) {
                            reply(body, answered)
                            answered = true
                        } else if (body.isEmpty()) {
                            flushTools()
                            literal(part)
                        }
                    }
                    "reasoning" -> {
                        if (
                            part.opt("text") == "" &&
                                string(part.optJSONObject("native"), "reasoningEncryptedContent")
                                    .isNotEmpty()
                        ) {
                            // Only the final pending indicator is rendered; it never splits tool
                            // groups.
                            val time = message.optJSONObject("time")
                            thinking =
                                role == "assistant" &&
                                    message.isNull("finish") &&
                                    (time == null || time.isNull("completed")) &&
                                    message.isNull("error")
                        } else {
                            flushTools()
                            literal(part)
                        }
                    }
                    else -> {
                        flushTools()
                        literal(part)
                    }
                }
            }
        val marker = message.optJSONObject("_factory_turn_marker")
        var turnError = if (marker == null || marker.isNull("error")) null else marker.opt("error")
        var error = if (message.isNull("error")) null else message.opt("error")
        if (role == "idle" && error != null) {
            turnError = error
            error = null
        }
        val literalFallback = !answered && onlyEmptyText && error == null && turnError == null
        val retryShown = role == "assistant" && showRetry(message)
        if (literalFallback && !retryShown) {
            flushTools()
            literal(message)
        } else if (!retryShown && role == "assistant" && !message.isNull("retry")) {
            flushTools()
            addLogBlock(mono(message.opt("retry")?.toString() ?: "null", MUTED))
        }
        if (answered && role == "assistant" && message.isNull("error")) {
            val footer = TranscriptFooterProjection.footer(message)
            if (footer.isNotEmpty()) {
                thinking = false
                flushTools()
                val view = footerSlot(footer)
                answerFooter = view
                turnFooter = view
                if (TranscriptFooterProjection.turnOutcome(marker) != null) {
                    if (!TranscriptNoticeProjection.isInterruption(marker?.opt("error")))
                        view.markOutcome(TranscriptFooterProjection.turnOutcome(marker))
                    turnFooter = null
                }
            }
        }
        if (turnError != null && (error == null || turnError.toString() != error.toString())) {
            failure(turnError, R.string.open_code_turn_failed)
        }
        if (error != null) failure(error, R.string.open_code_model_request_failed)
    }

    private fun appendUser(
        message: JSONObject,
        text: String,
        parts: JSONArray?,
        prompt: TranscriptPrompt.Metadata?,
        feedback: Boolean,
    ) {
        flushTools()
        fun project() = TranscriptPrompt.messageParts(message, text, parts, prompt, files)
        val (body, instructions, rework) = document?.prompt(message, prompt, ::project) ?: project()
        if (feedback) {
            user(body.substringAfter("\n\n", ""), body.substringBefore("\n\n") + instructions, true)
        } else if (prompt == null && body.isNotEmpty()) userPrompt(body)
        else
            user(
                body,
                instructions,
                prompt?.factoryOrder == true,
                role = prompt?.role.orEmpty(),
                rework = rework,
            )
    }

    private fun showRetry(message: JSONObject): Boolean {
        val notice = TranscriptNoticeProjection.retry(message) ?: return false
        flushTools()
        addNotice(notice)
        return true
    }

    private fun failure(error: Any, title: Int) {
        flushTools()
        addNotice(TranscriptNoticeProjection.failure(error, title))
    }

    private fun addNotice(notice: TranscriptNotice) {
        val key = blockKey()
        fun create() =
            TranscriptNoticeView.create(context, notice).also {
                insetLog(it)
                it.tag = key
            }
        val remove: () -> Unit
        if (document != null) {
            val entry = document.defer(key, notice, ::create)
            remove = { document.discard(entry) }
        } else {
            val view = create()
            rows.addView(view, LinearLayout.LayoutParams(-1, -2))
            remove = { rows.removeView(view) }
        }
        if ((notice.payload as? JSONObject)?.optString("message") != "Step interrupted")
            transientNotices.add(remove)
    }

    fun finish(showThinking: Boolean = true) {
        val showStatus = showThinking && thinking
        flushTools()
        if (showStatus)
            addLogBlock(
                TranscriptPanelView.plain(
                    context,
                    context.getString(R.string.open_code_thinking),
                    MUTED,
                    false,
                )
            )
        thinking = false
    }

    fun factoryControl(
        id: String,
        row: JSONObject,
        command: JSONObject? = null,
        transferred: Boolean = false,
    ) {
        flushTools()
        messageKey = "factory-control/$id"
        blockOrdinal = 0
        val note = string(row, "orchestration_note")
        val completed = transferred && string(command, "state") == "succeeded"
        block(listOf(row, command, transferred)) {
            TranscriptHandoffView(
                context,
                IntentFlow.factoryHandoffReceipt(context, row, command, transferred),
                if (completed) "" else note,
            )
        }
    }

    fun question(
        id: String,
        text: String,
        answer: String,
        status: String,
        automatic: Pair<String, String>? = null,
    ) {
        startQuestion(id)
        block(text to status) {
            TranscriptPanelView.question(context, text, status == "Beantwortet", fileDialog)
        }
        if (answer.isNotEmpty()) user(answer)
        if (automatic != null) {
            block(automatic) {
                TranscriptPanelView.plain(
                    context,
                    context.getString(R.string.question_answer_by_agent, automatic.first) +
                        "\n" +
                        context.getString(R.string.question_answer_reason, automatic.second),
                    MUTED,
                    true,
                )
            }
        }
        if (status.isNotEmpty() && status != "Beantwortet") block(status) { mono(status, MUTED) }
    }

    fun questionPlaintext(id: String, text: String) {
        startQuestion(id)
        block(text, log = true) { mono(text, TEXT) }
    }

    private fun startQuestion(id: String) {
        flushTools()
        messageKey = "question/$id"
        blockOrdinal = 0
    }

    private fun userPrompt(text: String) {
        if (spec == null || text != string(spec, "prompt")) {
            user(text)
            return
        }
        val parts = requireNotNull(TranscriptPrompt.Metadata.from(spec)).split(text)
        user(parts.user, parts.factory)
    }

    fun submittedPrompt(
        text: String,
        marker: Int,
        attachments: SubmittedPromptContent? = null,
        preview: ((Int) -> Unit)? = null,
        delivery: ((String) -> Unit)? = null,
        key: String? = null,
    ) {
        if (key != null) {
            messageKey = key
            blockOrdinal = 0
        }
        user(text, "", false, marker, attachments, preview, delivery)
    }

    private fun user(
        text: String,
        instructions: String = "",
        factoryOrder: Boolean = false,
        color: Int = if (factoryOrder) PETROL else BLUE,
        attachments: SubmittedPromptContent? = null,
        preview: ((Int) -> Unit)? = null,
        delivery: ((String) -> Unit)? = null,
        role: String = "",
        rework: TranscriptReworkPrompt? = null,
    ) {
        val rendered = bluePromptRendered
        bluePromptRendered = null
        if (text.isEmpty() && instructions.isEmpty() && attachments == null) return
        val key = blockKey()
        block(listOf(text, instructions, factoryOrder, color, attachments, role, rework), key) {
            TranscriptPromptView(
                context,
                TranscriptPromptUi.create(
                    text,
                    instructions,
                    factoryOrder,
                    color,
                    attachments,
                    role,
                    rework,
                ),
                key,
                expanded,
                fileDialog,
                preview,
                delivery,
            )
        }
        if (color == BLUE) rendered?.invoke()
    }

    private fun renderReply(
        body: String,
        orchestratorReply: Boolean,
        review: TranscriptReviewDecision?,
        answered: Boolean,
        reviewer: Boolean,
    ) {
        val anchor =
            if (reviewer && !answered) TranscriptReviewNavigation.answerKey(messageKey) else null
        if (review != null) {
            if (answered) return
            flushTools()
            val key = anchor ?: blockKey()
            block(review, key, log = true) {
                TranscriptPanelView.reviewResponse(context, review, key, expanded)
            }
            return
        }
        flushTools()
        if (orchestratorReply) {
            TranscriptOrchestratorTitle.parse(body, spec?.optString("prompt").orEmpty(), mcpChoices)
                ?.let {
                    block(it, log = true) { TranscriptPanelView.orchestratorTitle(context, it) }
                    return
                }
        }
        if (!orchestratorReply || !TranscriptJson.isDocument(body)) {
            markdown(body, anchor)
            return
        }
        block("json" to body, log = true) {
            column().apply {
                addView(
                    TranscriptRichTextView.code(context, body, TEXT, true, "json", true),
                    LinearLayout.LayoutParams(-1, -2),
                )
            }
        }
    }

    private fun markdown(body: String, key: String? = null) {
        block("markdown" to body, key ?: blockKey(), log = true) {
            column().also { markdown(it, body) }
        }
    }

    fun markdown(block: LinearLayout, body: String) {
        block.addView(
            TranscriptRichTextView.markdown(context, body, fileDialog),
            LinearLayout.LayoutParams(-1, -2),
        )
    }

    private fun column(): LinearLayout =
        LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

    private fun flushTools() {
        if (activities.isEmpty()) return
        val group = activities.toList()
        activities.clear()
        val key = "activity/" + group.first().key
        if (document != null) {
            document.activities(key, group, expanded, toolDialog)
            return
        }
        block(group, key) {
            TranscriptDisclosure(
                context,
                activityHeading(context, group),
                false,
                key,
                group,
                expanded,
                null,
                false,
            ) { details ->
                for (activity in group) renderActivity(details, activity, CELL)
            }
        }
    }

    fun taskGroup(caption: CharSequence, key: String, fill: (LinearLayout) -> Unit): LinearLayout =
        TranscriptDisclosure(context, caption, true, key, null, expanded, null, true, fill = fill)

    fun taskGroup(
        caption: CharSequence,
        key: String,
        state: Int,
        fill: (LinearLayout) -> Unit,
    ): LinearLayout =
        TranscriptDisclosure(context, caption, true, key, null, expanded, state, false, fill = fill)

    fun renderActivity(target: LinearLayout, activity: Activity, background: Int) {
        target.addView(
            ToolCardView.create(context, activity, background, toolDialog),
            LinearLayout.LayoutParams(-1, -2),
        )
    }

    private fun addLogBlock(view: View) {
        insetLog(view)
        addBlock(view)
    }

    private fun literal(value: JSONObject) {
        val attachments = files
        block(value, log = true) { mono(ArchiveContent.literal(value, attachments), MUTED) }
    }

    private fun block(
        content: Any,
        key: String = blockKey(),
        log: Boolean = false,
        inset: Int = 0,
        create: () -> View,
    ) {
        thinking = false
        fun build() =
            create().also {
                it.tag = key
                if (log) insetLog(it)
                if (inset != 0)
                    it.layoutParams =
                        LinearLayout.LayoutParams(-1, -2).apply {
                            marginStart = dp(inset)
                            marginEnd = dp(inset)
                        }
            }
        if (document != null) document.defer(key, content, ::build) else addBlock(build(), inset)
    }

    private fun footerSlot(text: String): FooterSlot {
        val key = blockKey()
        val slot = FooterSlot(TranscriptFooter(text))
        fun build() =
            TranscriptFooterView(context).also {
                it.show(slot.content)
                it.tag = key
                insetLog(it)
            }
        if (document != null) document.defer(key, slot, ::build)
        else slot.view = build().also { rows.addView(it, LinearLayout.LayoutParams(-1, -2)) }
        return slot
    }

    private fun addBlock(view: View, insetDp: Int = 0) {
        thinking = false
        if (view.tag == null) view.tag = blockKey()
        if (rows.isNotEmpty() && !boxed(view) && !boxed(rows.getChildAt(rows.childCount - 1)))
            line(rows, " ", TEXT)
        val params = LinearLayout.LayoutParams(-1, -2)
        if (insetDp != 0) {
            params.marginStart = dp(insetDp)
            params.marginEnd = dp(insetDp)
        }
        rows.addView(view, params)
    }

    private fun blockKey(): String = "message/$messageKey/${blockOrdinal++}"

    private fun boxed(view: View): Boolean =
        when (view) {
            is TranscriptPromptView,
            is TranscriptHandoffView -> true
            is TranscriptPanelView -> view.boxed()
            is ToolCardView -> view.boxed()
            else -> false
        }

    private fun line(parent: LinearLayout, value: String, color: Int): TranscriptPanelView =
        mono(value, color).also { parent.addView(it, LinearLayout.LayoutParams(-1, -2)) }

    private fun mono(value: String, color: Int): TranscriptPanelView =
        TranscriptPanelView.plain(context, value, color, true)

    private fun dp(value: Int): Int = FactoryStyle.dp(context, value)

    companion object {
        const val TASK_WAITING = 2
        private const val LOG_INSET_DP = 14

        fun insetLog(view: View) {
            val inset = FactoryStyle.dp(view.context, LOG_INSET_DP)
            view.setPaddingRelative(inset, view.paddingTop, inset, view.paddingBottom)
        }
    }
}
