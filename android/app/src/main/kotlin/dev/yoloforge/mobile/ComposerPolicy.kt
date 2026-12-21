package dev.yoloforge.mobile

/** Hardware Enter is consumed once; Shift+Enter and unrelated shortcuts stay with the text field. */
internal object ComposerPolicy {
    data class KeyResult(val consumed: Boolean, val delivery: String? = null)

    fun key(enter: Boolean, ctrl: Boolean, alt: Boolean, shift: Boolean, meta: Boolean, down: Boolean, repeat: Int, answering: Boolean): KeyResult {
        if (!enter || shift) return KeyResult(false)
        val deliveryShortcut = ctrl && !meta && !answering
        if ((ctrl || alt || meta) && !deliveryShortcut) return KeyResult(false)
        return KeyResult(true, PromptDelivery.shortcut(ctrl, alt, shift, meta, down, repeat))
    }

    fun acceptsImages(imageMime: Boolean, uriItems: List<Boolean>): Boolean =
        imageMime && uriItems.isNotEmpty() && uriItems.all { it }
}

internal data class ComposerAttachment(val id: Int, val name: String, val data: String = "")

internal data class ComposerUiState(
    val answering: Boolean = false,
    val editable: Boolean = true,
    val blocked: String? = null,
    val sendLabel: String = "Senden",
    val actionDescription: String = "Prompt senden",
    val attachVisible: Boolean = true,
    val attachLabel: String = "Bilder und Dateien hinzufügen",
    val attachBlocked: String? = null,
    val deliveryMenu: Boolean = false,
    val images: List<ComposerAttachment> = emptyList(),
    val files: List<ComposerAttachment> = emptyList(),
    val attachmentsEditable: Boolean = true,
)
