package dev.yoloforge.mobile

object ComposerPolicy {
    fun promptError(text: String, images: Collection<*>, files: Collection<*>): String? =
        if (text.isBlank() && images.isEmpty() && files.isEmpty()) "Text oder Anhang erforderlich"
        else null

    data class KeyResult(
        val consumed: Boolean,
        val delivery: String? = null,
        val newline: Boolean = false,
    )

    /** App-owned Enter bindings; Foundation's default Shift mapping has no newline command. */
    fun key(
        enter: Boolean,
        ctrl: Boolean,
        alt: Boolean,
        shift: Boolean,
        meta: Boolean,
        down: Boolean,
        repeat: Int,
        answering: Boolean,
        submitOnEnter: Boolean = true,
    ): KeyResult {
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
