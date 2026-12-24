package dev.yoloforge.mobile

/** App-owned Enter bindings; Foundation's default Shift mapping has no newline command. */
internal object ComposerPolicy {
    data class KeyResult(val consumed: Boolean, val delivery: String? = null, val newline: Boolean = false)

    fun key(enter: Boolean, ctrl: Boolean, alt: Boolean, shift: Boolean, meta: Boolean, down: Boolean, repeat: Int,
            answering: Boolean, submitOnEnter: Boolean = true): KeyResult {
        if (!enter) return KeyResult(false)
        if (shift) {
            if (ctrl || alt || meta) return KeyResult(false)
            return KeyResult(true, newline = down && repeat == 0)
        }
        if (!submitOnEnter) return KeyResult(false)
        val deliveryShortcut = ctrl && !meta && !answering
        if ((ctrl || alt || meta) && !deliveryShortcut) return KeyResult(false)
        return KeyResult(true, PromptDelivery.shortcut(ctrl, alt, shift, meta, down, repeat))
    }

    fun acceptsImages(imageMime: Boolean, uriItems: List<Boolean>): Boolean =
        imageMime && uriItems.isNotEmpty() && uriItems.all { it }

    fun normalAttachmentTarget(path: String?, ui: ComposerUiState, visible: Boolean): Boolean =
        path != null && !ui.answering && ui.editable && ui.attachBlocked == null && visible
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
    val intentImplementation: Boolean = false,
    val defaultDelivery: String = "queue",
    val images: List<ComposerAttachment> = emptyList(),
    val files: List<ComposerAttachment> = emptyList(),
    val attachmentsEditable: Boolean = true,
)
