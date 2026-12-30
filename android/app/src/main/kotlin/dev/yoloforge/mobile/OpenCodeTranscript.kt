package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Typeface
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.isNotEmpty
import dev.yoloforge.mobile.FactoryStyle.AMBER
import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.GREEN
import dev.yoloforge.mobile.FactoryStyle.RED
import dev.yoloforge.mobile.FactoryStyle.CELL
import dev.yoloforge.mobile.FactoryStyle.MUTED
import dev.yoloforge.mobile.FactoryStyle.PETROL
import dev.yoloforge.mobile.FactoryStyle.TEXT
import java.util.function.BiConsumer
import java.util.function.Consumer
import java.util.function.IntConsumer
import java.util.function.IntFunction
import java.util.regex.Pattern
import org.json.JSONArray
import org.json.JSONObject

/** Read-only transcript orchestration. Archive content never loads URLs automatically. */
internal class OpenCodeTranscript @JvmOverloads constructor(
    private val rows: LinearLayout,
    private val spec: JSONObject? = null,
    private val expanded: MutableSet<String> = HashSet(),
    private val preview: Consumer<JSONObject>? = null,
    private val projectedScripts: Boolean = false,
    private val toolDialog: BiConsumer<ToolKey, Activity>? = null,
    private val fileDialog: Consumer<String>? = null,
    private val modelAccesses: JSONArray? = null,
    private val mcpChoices: JSONArray? = null,
) {
    private val context = rows.context
    private var messageKey = ""
    private var blockOrdinal = 0
    private var answerFooter: TranscriptFooterView? = null
    private var turnFooter: TranscriptFooterView? = null
    private val transientNotices = ArrayList<TranscriptNoticeView>()
    private var thinking = false
    private var executionEnded = false
    private var activityTurn = ActivityTurn()
    private val backgroundShells = TranscriptBackgroundShells()
    private val activities = ArrayList<Activity>()
    private var bluePromptRendered: Runnable? = null

    class ActivityTurn : TranscriptActivityTurn()

    data class Activity @JvmOverloads constructor(
        private val kind: String,
        private val value: JSONObject,
        private val command: String,
        private val output: String?,
        private val key: String,
        private val toolKey: ToolKey?,
        private val turn: ActivityTurn? = null,
        val background: TranscriptBackgroundShells.Task? = null,
    ) {
        fun kind(): String = kind
        fun value(): JSONObject = value
        fun command(): String = command
        fun output(): String? = output
        fun key(): String = key
        fun toolKey(): ToolKey? = toolKey
        fun turn(): ActivityTurn? = background?.lifetime ?: turn
        fun isBackground(): Boolean = background != null ||
            (kind == "command" && value.optString("type", value.optString("role")) == "synthetic")
        fun attribute(name: String): String? {
            val text = value.optString("text").ifEmpty { nativeParts(value)?.optJSONObject(0)?.optString("text").orEmpty() }
            return Regex("""\b${Regex.escape(name)}=(["'])(.*?)\1""").find(text.substringBefore("command="))?.groupValues?.get(2)
        }
        fun status(): String {
            background?.result?.let { return it.status() }
            if (value.optString("type", value.optString("role")) == "synthetic" && kind == "command") {
                return if (attribute("state") in listOf("failed", "error", "cancelled", "interrupted"))
                    "failed" else "completed"
            }
            return ProjectAutomation.toolStatus(value)
        }

        fun running(): Boolean {
            if (background != null) return background.running()
            val active = (output == null || value.optString("type", value.optString("role")) == "shell") &&
                ProjectAutomation.toolRunning(value)
            if (TranscriptToolHeading.shell(TranscriptToolHeading.name(value)) ||
                value.optString("type", value.optString("role")) == "shell") return active
            return turn?.running(active) ?: active
        }
    }

    data class ToolKey(private val message: String, private val index: Int, private val id: String) {
        fun message(): String = message
        fun index(): Int = index
        fun id(): String = id

        fun resolve(value: JSONObject): Activity? {
            if (index < 0) return commandActivity(value, message)
            val parts = nativeParts(value) ?: return null
            var part = parts.optJSONObject(index)
            if (isTool(part) && (id.isEmpty() || id == callId(requireNotNull(part)))) {
                return toolActivity(requireNotNull(part), message, index)
            }
            if (id.isNotEmpty()) for (candidate in 0 until parts.length()) {
                part = parts.optJSONObject(candidate)
                if (isTool(part) && id == callId(requireNotNull(part))) return toolActivity(requireNotNull(part), message, candidate)
            }
            return null
        }
    }

    data class ToolHeading(private val name: String, private val text: String, private val argumentKey: String, private val showRawInput: Boolean) {
        fun name(): String = name
        fun text(): String = text
        fun argumentKey(): String = argumentKey
        fun showRawInput(): Boolean = showRawInput
    }

    data class PreviewLine(private val text: CharSequence, private val color: Int, private val active: Boolean) {
        fun text(): CharSequence = text
        fun color(): Int = color
        fun active(): Boolean = active
    }

    fun execution(command: JSONObject?): OpenCodeTranscript {
        executionEnded = executionFinished(command)
        if (executionEnded) {
            activityTurn.complete()
        }
        return this
    }

    private fun nextActivityTurn(): ActivityTurn = ActivityTurn().also {
        if (executionEnded) it.complete()
    }

    private fun addActivity(activity: Activity) {
        if (activity.value().optString("type", activity.value().optString("role")) == "synthetic" &&
            activity.kind() == "command" && backgroundShells.complete(activity)) return
        activities.add(Activity(activity.kind(), activity.value(), activity.command(), activity.output(),
            activity.key(), activity.toolKey(), activityTurn, backgroundShells.launch(activity.value())))
    }

    fun onBluePromptRendered(callback: Runnable?) { bluePromptRendered = callback }

    @JvmOverloads
    fun append(
        message: JSONObject,
        key: String = message.optString("id"),
        forms: List<OpenCodeQuestion> = emptyList(),
        prompt: TranscriptPrompt.Metadata? = null,
        action: DirectAction? = null,
        openAction: Runnable? = null,
        releaseDeferred: Boolean = false,
        deferRelease: Runnable? = null,
        archiveChat: Runnable? = null,
        followUp: ((DirectAction.Offer) -> TranscriptActionView?)? = null,
    ) {
        val role = message.optString("type", message.optString("role"))
        if (TranscriptNoticeProjection.recovered(message)) {
            transientNotices.forEach(rows::removeView)
            transientNotices.clear()
        }
        if (role == "user" && TranscriptSubagentResult.parse(message) == null) {
            flushTools()
            turnFooter = null
            activityTurn.complete()
            activityTurn = nextActivityTurn()
        }
        val completed = activityTurnComplete(message)
        if (completed) activityTurn.complete()
        appendMessage(message, key, forms, prompt, followUp)
        if (completed) {
            flushTools()
            activityTurn = nextActivityTurn()
        }
        bluePromptRendered = null
        if (action?.kind() == DirectAction.Kind.RELEASE) {
            flushTools()
            if (releaseDeferred) {
                addLogBlock(TranscriptActionView(context, "Chat archivieren", archiveChat, false))
            } else {
                addLogBlock(TranscriptActionView(context, "Release vorbereiten", openAction, action.consumeOnOpen()))
                addLogBlock(TranscriptActionView(context, "Ich release später", deferRelease, false))
            }
        }
        val openPreview = preview ?: return
        try {
            for (file in ArchiveContent.files(message)) {
                if (file.optString("status") != "captured" || !MainActivity.previewableImage(file)) continue
                flushTools()
                val image = ImageAttachments.thumbnail(context, file, { ArchiveContent.bytes(file) }, { openPreview.accept(file) })
                image.fitContent = true
                val strip = LinearLayout(context)
                strip.addView(image, LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                addBlock(strip, LOG_INSET_DP)
            }
        } catch (_: Exception) {
            // A malformed attachment does not hide the rest of the message.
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
            addBlock(TranscriptPanelView.subagent(context, subagent, fileDialog))
            return
        }
        if (role == "idle") {
            flushTools()
            if (turnOutcome(message) != null) {
                if (!TranscriptNoticeProjection.isInterruption(message.opt("error"))) {
                    val target = turnFooter ?: TranscriptFooterView(context, "").also { addLogBlock(it) }
                    target.markOutcome(turnOutcome(message))
                }
                message.opt("error")?.takeUnless { it == JSONObject.NULL }
                    ?.let { failure(it, R.string.open_code_turn_failed) }
            } else addLogBlock(mono(message.toString(), MUTED))
            turnFooter = null
            return
        }
        // A bounded excerpt has only kind/text, not the native status fields.
        if (role == "compaction" && (!message.isNull("type") || !message.isNull("role"))) {
            flushTools()
            addBlock(TranscriptPanelView.compaction(context, TranscriptCompaction.project(message), fileDialog))
            return
        }
        if (role == "factory_publication") {
            val outcome = string(message.optJSONObject("publication"), "outcome")
            val status = when (outcome) {
                "local", "managed" -> "Änderungen übernommen"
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
        val parts = nativeParts(message)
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
            addLogBlock(mono(context.getString(R.string.open_code_model_switched, modelSwitch), MUTED))
            return
        }
        val emptyModel = emptyAssistantModel(message)
        if (emptyModel != null) {
            flushTools()
            addLogBlock(mono(context.getString(R.string.open_code_empty_assistant, emptyModel), MUTED))
            return
        }
        if (message.optBoolean("truncated") && !text.endsWith("…")) text += "…"
        val finish = string(message, "finish")
        val decisionReply = role == "assistant" && message.isNull("error") &&
            (finish.isEmpty() || finish == "stop") && spec != null
        val orchestratorReply = decisionReply && spec?.optBoolean("manual_turn") == false &&
            IntentFlow.orchestratorRole(string(spec, "role"))
        val content = string(message, "content")
        val review = if (decisionReply && string(spec, "role") == "reviewer" && !message.optBoolean("truncated")) {
            TranscriptReviewDecision.parse(text, content, parts)
        } else null
        val offers = if (followUp == null) emptyList() else DirectAction.offers(message, key)
        var offerIndex = 0
        fun reply(source: String, previous: Boolean) {
            val blocks = DirectAction.blocks(source)
            var prior = previous
            for (block in blocks.actions) {
                renderReply(block.brief(), orchestratorReply, review, prior)
                prior = true
                if (block.kind() == DirectAction.Kind.FOLLOW_UP) {
                    offers.getOrNull(offerIndex++)?.let { followUp?.invoke(it) }?.let { flushTools(); addLogBlock(it) }
                }
            }
            if (blocks.tail.isNotBlank()) renderReply(blocks.tail, orchestratorReply, review, prior)
        }
        var answered = TextPolicy.trim(text).isNotEmpty()
        if (answered) reply(text, false)
        if (TextPolicy.trim(content).isNotEmpty() && content != text) {
            reply(content, answered)
            answered = true
        }
        var onlyEmptyText = true
        if (parts != null) for (index in 0 until parts.length()) {
            val part = parts.optJSONObject(index)
            if (TranscriptNativeProjection.emptyTextPart(part)) continue
            onlyEmptyText = false
            if (part == null) {
                flushTools()
                addLogBlock(mono(parts.opt(index).toString(), MUTED))
                continue
            }
            when (part.optString("type")) {
                "tool", "tool-call", "tool_call", "tool-result", "tool_result" -> {
                    thinking = false
                    if (projectedScripts && ProjectAutomation.scriptCommand(part).isNotEmpty()) {
                        flushTools()
                        continue
                    }
                    if (TranscriptToolHeading.name(part) == "subagent") {
                        flushTools()
                        val activity = toolActivity(part, key, index)
                        val block = TranscriptPanelView.subagentStart(context, activity, toolDialog?.let { callback -> {
                            callback.accept(requireNotNull(activity.toolKey()), activity)
                        } })
                        addBlock(block)
                    } else addActivity(toolActivity(part, key, index))
                    val question = OpenCodeQuestion.archivedText(part)
                    if (question.isNotEmpty() && OpenCodeQuestion.presentationPrompts(part).isEmpty() &&
                        forms.none { it.matchesPart(part) }) {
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
                        addLogBlock(mono(part.toString(), MUTED))
                    }
                }
                "reasoning" -> {
                    if (part.opt("text") == "" && string(part.optJSONObject("native"), "reasoningEncryptedContent").isNotEmpty()) {
                        // Only the final pending indicator is rendered; it never splits tool groups.
                        val time = message.optJSONObject("time")
                        thinking = role == "assistant" && message.isNull("finish") &&
                            (time == null || time.isNull("completed")) && message.isNull("error")
                    } else {
                        flushTools()
                        addLogBlock(mono(part.toString(), MUTED))
                    }
                }
                else -> {
                    flushTools()
                    addLogBlock(mono(part.toString(), MUTED))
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
            addLogBlock(mono(message.toString(), MUTED))
        } else if (!retryShown && role == "assistant" && !message.isNull("retry")) {
            flushTools()
            addLogBlock(mono(message.opt("retry")?.toString() ?: "null", MUTED))
        }
        if (answered && role == "assistant" && message.isNull("error")) {
            val footer = TranscriptFooterProjection.footer(message)
            if (footer.isNotEmpty()) {
                thinking = false
                flushTools()
                val view = TranscriptFooterView(context, footer)
                answerFooter = view
                rows.addView(view, LinearLayout.LayoutParams(-1, -2))
                insetLog(view)
                view.tag = blockKey()
                turnFooter = view
                if (turnOutcome(marker) != null) {
                    if (!TranscriptNoticeProjection.isInterruption(marker?.opt("error"))) view.markOutcome(turnOutcome(marker))
                    turnFooter = null
                }
            }
        }
        if (turnError != null && (error == null || turnError.toString() != error.toString())) {
            failure(turnError, R.string.open_code_turn_failed)
        }
        if (error != null) failure(error, R.string.open_code_model_request_failed)
    }

    private fun appendUser(message: JSONObject, text: String, parts: JSONArray?, prompt: TranscriptPrompt.Metadata?, feedback: Boolean) {
        flushTools()
        val body = StringBuilder()
        val instructions = StringBuilder()
        appendPromptText(body, instructions, text, prompt)
        if (parts != null) for (index in 0 until parts.length()) {
            val part = parts.optJSONObject(index)
            if (part != null && part.optString("type") == "text") {
                if (text != string(part, "text")) appendPromptText(body, instructions, string(part, "text"), prompt)
            } else if (parts.opt(index) != null) appendLine(body, parts.opt(index).toString())
        }
        val content = string(message, "content")
        if (content != text) appendPromptText(body, instructions, content, prompt)
        val last = if (instructions.isNotEmpty()) instructions else body
        if (message.optBoolean("truncated") && !last.toString().endsWith("…")) last.append('…')
        if (feedback) {
            val result = body.toString()
            user(result.substringAfter("\n\n", ""), result.substringBefore("\n\n") + instructions, true)
        }
        else if (prompt == null && body.isNotEmpty()) userPrompt(body.toString())
        else user(body.toString(), instructions.toString(), prompt?.factoryOrder() == true, role = prompt?.role.orEmpty())
    }

    private fun showRetry(message: JSONObject): Boolean {
        val notice = TranscriptNoticeProjection.retry(message) ?: return false
        flushTools()
        addNotice(TranscriptNoticeView.create(context, notice))
        return true
    }

    private fun failure(error: Any, title: Int) {
        flushTools()
        addNotice(TranscriptNoticeView.create(context, TranscriptNoticeProjection.failure(error, title)))
    }

    private fun addNotice(view: TranscriptNoticeView) {
        insetLog(view)
        view.tag = blockKey()
        rows.addView(view, LinearLayout.LayoutParams(-1, -2))
        if (view.resolvedByModelOutput()) transientNotices.add(view)
    }

    @JvmOverloads
    fun finish(showThinking: Boolean = true) {
        val showStatus = showThinking && thinking
        flushTools()
        if (showStatus) addLogBlock(TranscriptPanelView.plain(context, context.getString(R.string.open_code_thinking), MUTED, false))
        thinking = false
    }

    @JvmOverloads
    fun factoryControl(id: String, row: JSONObject, command: JSONObject? = null, transferred: Boolean = false) {
        flushTools()
        messageKey = "factory-control/$id"
        blockOrdinal = 0
        val note = string(row, "orchestration_note")
        val completed = transferred && string(command, "state") == "succeeded"
        addBlock(TranscriptHandoffView(context, IntentFlow.factoryHandoffReceipt(context, row, command, transferred), if (completed) "" else note))
    }

    fun question(id: String, text: String, answer: String, status: String, automatic: Pair<String, String>? = null) {
        flushTools()
        // A question can move when an older page arrives; its scroll anchor moves with it.
        messageKey = "question/$id"
        blockOrdinal = 0
        addBlock(TranscriptPanelView.question(context, text, status == "Beantwortet", fileDialog))
        if (answer.isNotEmpty()) user(answer)
        if (automatic != null) {
            addBlock(TranscriptPanelView.plain(context,
                context.getString(R.string.question_answer_by_agent, automatic.first) + "\n" +
                    context.getString(R.string.question_answer_reason, automatic.second), MUTED, true))
        }
        if (status.isNotEmpty() && status != "Beantwortet") line(rows, status, MUTED).tag = blockKey()
    }

    private fun userPrompt(text: String) {
        if (spec == null || text != string(spec, "prompt")) {
            user(text)
            return
        }
        val parts = requireNotNull(TranscriptPrompt.Metadata.from(spec)).split(text)
        user(parts.user(), parts.factory())
    }

    @JvmOverloads
    fun submittedPrompt(
        text: String,
        marker: Int,
        attachments: SubmittedPromptContent? = null,
        preview: IntConsumer? = null,
        delivery: Consumer<String>? = null,
        key: String? = null,
    ) {
        if (key != null) { messageKey = key; blockOrdinal = 0 }
        user(text, "", false, marker, attachments, preview, delivery)
    }

    private fun user(
        text: String,
        instructions: String = "",
        factoryOrder: Boolean = false,
        color: Int = if (factoryOrder) PETROL else BLUE,
        attachments: SubmittedPromptContent? = null,
        preview: IntConsumer? = null,
        delivery: Consumer<String>? = null,
        role: String = "",
    ) {
        val rendered = bluePromptRendered
        bluePromptRendered = null
        if (text.isEmpty() && instructions.isEmpty() && attachments == null) return
        val key = blockKey()
        val view = TranscriptPromptView(context, TranscriptPromptUi.create(text, instructions, factoryOrder, color, attachments,
            role),
            key, expanded, fileDialog, preview, delivery)
        view.tag = key
        addBlock(view)
        if (color == BLUE) rendered?.run()
    }

    private fun renderReply(body: String, orchestratorReply: Boolean, review: TranscriptReviewDecision?, answered: Boolean) {
        if (review != null) {
            if (answered) return
            flushTools()
            addLogBlock(TranscriptPanelView.review(context, review.status(), review.color(), review.reason(),
                review.problem(), review.evidence(), review.followup()))
            return
        }
        flushTools()
        if (orchestratorReply) {
            TranscriptOrchestratorTitle.parse(body, spec?.optString("prompt").orEmpty(), mcpChoices)?.let {
                addLogBlock(TranscriptPanelView.orchestratorTitle(context, it))
                return
            }
        }
        if (!orchestratorReply || !TranscriptJson.isDocument(body)) {
            markdown(body)
            return
        }
        val block = column()
        block.addView(TranscriptRichTextView.code(context, body, TEXT, true, "json", true), LinearLayout.LayoutParams(-1, -2))
        addLogBlock(block)
    }

    private fun markdown(body: String) {
        val block = column()
        markdown(block, body)
        addLogBlock(block)
    }

    fun markdown(block: LinearLayout, body: String) {
        block.addView(TranscriptRichTextView.markdown(context, body, fileDialog), LinearLayout.LayoutParams(-1, -2))
    }

    private fun column(): LinearLayout = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

    private fun flushTools() {
        if (activities.isEmpty()) return
        val group = activities.toList()
        activities.clear()
        val commands = group.count { it.kind() == "command" }
        val instructions = group.count { it.kind() == "instruction" }
        val tools = group.size - commands - instructions
        val counts = ArrayList<String>()
        if (commands > 0) counts.add(activityCount(R.plurals.open_code_commands, commands))
        if (tools > 0) counts.add(activityCount(R.plurals.open_code_tools, tools))
        if (instructions > 0) counts.add(activityCount(R.plurals.open_code_instructions, instructions))
        val key = "activity/" + group.first().key()
        val block = TranscriptDisclosure(context, counts.joinToString(", "), false, key, group, expanded, null, false) { details ->
            for (activity in group) renderActivity(details, activity, CELL)
        }
        block.tag = key
        addBlock(block)
    }

    private fun activityCount(resource: Int, count: Int): String =
        context.resources.getQuantityString(resource, count, count.toLong())

    fun taskGroup(caption: CharSequence, key: String, fill: Consumer<LinearLayout>): LinearLayout =
        TranscriptDisclosure(context, caption, true, key, null, expanded, null, true, fill)

    fun taskGroup(caption: CharSequence, key: String, state: Int, fill: Consumer<LinearLayout>): LinearLayout =
        TranscriptDisclosure(context, caption, true, key, null, expanded, state, false, fill)

    fun renderActivity(target: LinearLayout, activity: Activity, background: Int) {
        target.addView(ToolCardView.create(context, activity, background, toolDialog), LinearLayout.LayoutParams(-1, -2))
    }

    fun scriptOutput(part: JSONObject) { renderActivity(rows, toolActivity(part, "", 0), CELL) }

    private fun addLogBlock(view: View) {
        insetLog(view)
        addBlock(view)
    }

    private fun addBlock(view: View, insetDp: Int = 0) {
        thinking = false
        if (view.tag == null) view.tag = blockKey()
        if (rows.isNotEmpty() && !boxed(view) && !boxed(rows.getChildAt(rows.childCount - 1))) line(rows, " ", TEXT)
        val params = LinearLayout.LayoutParams(-1, -2)
        if (insetDp != 0) {
            params.marginStart = dp(insetDp)
            params.marginEnd = dp(insetDp)
        }
        rows.addView(view, params)
    }

    private fun blockKey(): String = "message/$messageKey/${blockOrdinal++}"

    private fun boxed(view: View): Boolean = when (view) {
        is TranscriptPromptView, is TranscriptHandoffView -> true
        is TranscriptPanelView -> view.boxed()
        is ToolCardView -> view.boxed()
        else -> false
    }

    private fun line(parent: LinearLayout, value: String, color: Int): TranscriptPanelView = mono(value, color).also {
        parent.addView(it, LinearLayout.LayoutParams(-1, -2))
    }

    private fun mono(value: String, color: Int): TranscriptPanelView = TranscriptPanelView.plain(context, value, color, true)
    private fun dp(value: Int): Int = FactoryStyle.dp(context, value)

    companion object {
        const val TASK_WAITING = 2
        private const val LOG_INSET_DP = 14
        private val shellResult = Pattern.compile("(?s)^<background-result\\s+([^>]*?\\bkind=(?:\"shell\"|'shell'))\\s+[^>]*?\\bcommand=([\"'])(.*?)\\2>\\s*(.*?)\\s*</background-result>$")

        @JvmStatic fun executionFinished(command: JSONObject?): Boolean = TranscriptNativeProjection.executionFinished(command)
        @JvmStatic fun nativeParts(message: JSONObject): JSONArray? = TranscriptNativeProjection.nativeParts(message)
        @JvmStatic fun activityTurnComplete(message: JSONObject?): Boolean = TranscriptNativeProjection.activityTurnComplete(message)
        @JvmStatic fun turnOutcome(value: JSONObject?): String? = TranscriptFooterProjection.turnOutcome(value)
        @JvmStatic fun emptyAssistantModel(message: JSONObject): String? = TranscriptNativeProjection.emptyAssistantModel(message)
        @JvmStatic fun plainAssistantText(message: JSONObject): String = TranscriptNativeProjection.plainAssistantText(message)
        @JvmStatic fun diagnosticFields(payload: Any?): String = TranscriptDiagnostics.fields(payload)
        @JvmStatic fun isPromptMarkdown(text: String): Boolean = TranscriptMarkdown.isPromptMarkdown(text)
        @JvmStatic fun localFileTarget(target: String): Boolean = TranscriptMarkdown.localFileTarget(target)
        @JvmStatic fun markdownHtml(prose: String): String = TranscriptMarkdown.html(prose)
        @JvmStatic fun previewLines(transcript: View): List<PreviewLine> = TranscriptPreviewCollector.lines(transcript)

        @JvmStatic
        fun toolHeading(part: JSONObject, rawInput: Any?, label: IntFunction<String>): ToolHeading =
            TranscriptToolHeading.project(part, rawInput, label)

        @JvmStatic
        fun insetLog(view: View) {
            val inset = FactoryStyle.dp(view.context, LOG_INSET_DP)
            view.setPaddingRelative(inset, view.paddingTop, inset, view.paddingBottom)
        }


        private fun commandActivity(message: JSONObject, key: String): Activity? {
            val role = message.optString("type", message.optString("role"))
            val selection = ToolKey(key, -1, "")
            if (role == "shell") {
                val output = message.opt("output")
                return Activity("command", message, string(message, "command"),
                    if (output is JSONObject) string(output, "output") else string(message, "output"), key, selection)
            }
            if (role == "synthetic") {
                val text = string(message, "text").ifEmpty {
                    val parts = nativeParts(message)
                    if (parts?.length() == 1) parts.optJSONObject(0)?.optString("text").orEmpty() else ""
                }
                val match = shellResult.matcher(TextPolicy.trim(text))
                if (match.matches()) return Activity("command", message, requireNotNull(match.group(3)),
                    match.group(4), key, selection)
            }
            return CompactToolCall.instructionActivity(message, key)
        }

        private fun isTool(part: JSONObject?): Boolean =
            part != null && part.optString("type") in listOf("tool", "tool-call", "tool_call", "tool-result", "tool_result")

        private fun callId(part: JSONObject): String {
            for (key in listOf("callId", "callID", "id")) {
                val id = string(part, key)
                if (id.isNotEmpty()) return id
            }
            return ""
        }

        private fun toolActivity(part: JSONObject, key: String, index: Int): Activity =
            Activity(if (TranscriptToolHeading.shell(TranscriptToolHeading.name(part))) "command" else "tool",
                part, "", null, "$key/$index", ToolKey(key, index, callId(part)))

        private fun appendPromptText(body: StringBuilder, instructions: StringBuilder, text: String, prompt: TranscriptPrompt.Metadata?) {
            if (prompt == null || text.isEmpty()) {
                appendLine(body, text)
                return
            }
            val parts = prompt.split(text)
            appendLine(body, parts.user())
            appendLine(instructions, parts.factory())
        }

        private fun string(value: JSONObject?, key: String): String = TranscriptNativeProjection.string(value, key)

        private fun appendLine(out: StringBuilder, value: String) {
            if (value.isEmpty()) return
            if (out.isNotEmpty()) out.append('\n')
            out.append(value)
        }
    }
}
