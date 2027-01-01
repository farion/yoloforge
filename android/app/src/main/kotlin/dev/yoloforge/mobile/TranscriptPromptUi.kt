package dev.yoloforge.mobile

import org.json.JSONObject

internal enum class SubmittedDeliveryAction(val wire: String, val label: Int, val icon: Int) {
    QUEUE("queue", R.string.prompt_delivery_queue, R.drawable.ic_clock),
    STEER("steer", R.string.prompt_delivery_steer, R.drawable.ic_caret_right),
    INTERRUPT("interrupt", R.string.prompt_delivery_interrupt, R.drawable.ic_pause),
    CANCEL("cancel", R.string.prompt_delivery_cancel, R.drawable.ic_trash),
}

internal data class SubmittedDelivery(
    val mode: Int,
    val actions: List<SubmittedDeliveryAction>,
    val blocked: String?,
    val pending: Boolean,
    val error: String,
    val feedback: androidx.compose.runtime.State<DeliveryAttempt?>? = null,
)

/** Immutable display snapshot; references, IDs and writes remain with the existing caller. */
internal data class SubmittedPromptContent(
    val images: List<ComposerAttachment>,
    val files: List<String>,
    val delivery: SubmittedDelivery?,
    val transferring: Boolean = false,
) {
    companion object {
        fun create(
            images: List<JSONObject>,
            files: List<String>,
            delivery: JSONObject?,
            blocker: String?,
            implementation: Boolean = false,
            feedback: DeliveryFeedback? = null,
        ): SubmittedPromptContent {
            val status =
                delivery?.let {
                    val actual = it.optString("actual")
                    val canChange =
                        PromptDelivery.canChange(
                            actual,
                            it.optBoolean("pending"),
                            it.optString("operation_id"),
                            it.optString("prompt_request_id"),
                        )
                    SubmittedDelivery(
                        when (actual) {
                            "preparing" ->
                                if (it.optString("requested") == "steer") R.string.prompt_mode_steer
                                else R.string.prompt_mode_queue
                            "queue" -> R.string.prompt_mode_queue
                            "interrupting" -> R.string.prompt_mode_interrupting
                            else -> R.string.prompt_mode_steer
                        },
                        SubmittedDeliveryAction.entries.filter { action ->
                            action.wire in PromptDelivery.actions(actual) &&
                                (!implementation || action != SubmittedDeliveryAction.QUEUE)
                        },
                        blocker,
                        !canChange,
                        if (it.isNull("error")) "" else it.optString("error"),
                        feedback?.row(it.optString("prompt_request_id")),
                    )
                }
            return SubmittedPromptContent(
                images.mapIndexed { index, image ->
                    ComposerAttachment(
                        index,
                        image.optString("name", "Bild"),
                        image.optString("data"),
                    )
                },
                files.toList(),
                status,
            )
        }
    }
}

/** Keeps the literal/Markdown decision independent of composition; layout owns box spacing. */
internal data class TranscriptPromptUi(
    val text: String,
    val instructions: String,
    val factoryOrder: Boolean,
    val marker: Int,
    val submitted: SubmittedPromptContent?,
    val body: List<RichTranscriptBlock>,
    val markdown: Boolean,
    val literal: String,
    val factoryCode: List<RichTranscriptBlock>,
    val purpose: Int,
    val rework: TranscriptReworkPrompt? = null,
) {
    val background: Int
        get() = if (factoryOrder) FactoryStyle.FACTORY_BACKGROUND else FactoryStyle.CELL

    val empty: Boolean
        get() = text.isEmpty() && instructions.isEmpty() && submitted == null

    val disclosureLabel: Int
        get() =
            when {
                rework != null -> R.string.rework_full_order
                factoryOrder -> R.string.factory_full_request
                else -> R.string.prompt_additional_instructions
            }

    companion object {
        fun create(
            text: String,
            instructions: String,
            factoryOrder: Boolean,
            marker: Int,
            submitted: SubmittedPromptContent?,
            role: String = "",
            rework: TranscriptReworkPrompt? = null,
        ): TranscriptPromptUi {
            val markdown = TranscriptMarkdown.isPromptMarkdown(text)
            return TranscriptPromptUi(
                text,
                instructions,
                factoryOrder,
                marker,
                submitted,
                if (markdown) TranscriptRichTextProjection.markdown(text) else emptyList(),
                markdown,
                text,
                if (instructions.isEmpty() || rework != null) emptyList()
                else
                    listOf(
                        RichTranscriptBlock.Code(
                            TranscriptCode.project(instructions, "", false),
                            FactoryStyle.MUTED,
                            false,
                        )
                    ),
                if (rework == null) purpose(role, instructions.ifEmpty { text })
                else R.string.rework_order,
                rework,
            )
        }

        fun purpose(role: String, text: String): Int =
            when (role) {
                "merger" ->
                    when {
                        text.contains("Resolve the Git conflict ") ||
                            text.contains("Resolve the integration conflict only.") ||
                            text.contains("Resolve the reviewed change against the target pin") ->
                            R.string.factory_purpose_conflict
                        text.contains("This is automatic maintenance, not a\nuser conversation.") ->
                            R.string.factory_purpose_repair
                        else -> R.string.factory_purpose_merge
                    }
                "reviewer" -> R.string.factory_purpose_review
                "supervisor" -> R.string.factory_purpose_supervisor
                "memorizer",
                "orchestrator-memory" -> R.string.factory_purpose_memory
                "orchestrator-question" -> R.string.factory_purpose_question
                "orchestrator" -> R.string.factory_purpose_plan
                else -> 0
            }
    }
}
