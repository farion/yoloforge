package dev.yoloforge.mobile

/** Snapshot values only: recomposition cannot mutate or submit a reply. */
internal data class QuestionReplyUiState(
    val version: String,
    val index: Int,
    val tabs: List<Tab>,
    val review: List<String>?,
    val heading: String,
    val options: List<Option>,
    val multiple: Boolean,
    val locked: Boolean,
    val promptToggle: Boolean,
    val writingPrompt: Boolean,
) {
    data class Tab(val title: String, val state: Readiness)

    data class Option(
        val value: String,
        val label: String,
        val selected: Boolean,
        val custom: Boolean,
    )

    enum class Readiness {
        READY,
        OPEN,
        OPTIONAL,
    }
}

internal object QuestionReplyProjection {
    fun from(
        reply: OpenCodeQuestion.Reply,
        locked: Boolean,
        promptToggle: Boolean,
        writingPrompt: Boolean,
    ): QuestionReplyUiState {
        val choice = reply.active()
        val multiple = choice != null && OpenCodeQuestion.multiple(choice.schema)
        val options =
            choice
                ?.options
                ?.map {
                    QuestionReplyUiState.Option(
                        it.optString("value"),
                        OpenCodeQuestion.optionText(it),
                        (multiple || !choice.own) && it.optString("value") in choice.selected,
                        false,
                    )
                }
                ?.toMutableList() ?: ArrayList()
        if (
            choice != null &&
                choice.schema.optBoolean("custom") &&
                (choice.options.isNotEmpty() || multiple)
        ) {
            options.add(QuestionReplyUiState.Option("", "Eigene Antwort", choice.own, true))
        }
        return QuestionReplyUiState(
            version = reply.question.version(),
            index = reply.index,
            tabs =
                if (reply.multi())
                    reply.choices.map {
                        QuestionReplyUiState.Tab(
                            it.title(),
                            when {
                                it.valid() -> QuestionReplyUiState.Readiness.READY
                                it.required() || it.started() -> QuestionReplyUiState.Readiness.OPEN
                                else -> QuestionReplyUiState.Readiness.OPTIONAL
                            },
                        )
                    }
                else emptyList(),
            review =
                if (reply.review())
                    reply.choices.map {
                        val value = it.preview()
                        val preview =
                            if (TextPolicy.blank(value)) {
                                if (it.required()) "Antwort fehlt" else "Keine Antwort"
                            } else value
                        "${it.title()}: $preview"
                    }
                else null,
            heading = choice?.let { OpenCodeQuestion.questionText(it.schema) } ?: "",
            options = options.toList(),
            multiple = multiple,
            locked = locked,
            promptToggle = promptToggle,
            writingPrompt = writingPrompt,
        )
    }
}
