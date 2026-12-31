package dev.yoloforge.mobile

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.ui.text.TextRange

/** In-memory editing state. Programmatic restores are never echoed as user edits. */
internal class ComposerTextState(initialText: String) {
    val field = TextFieldState(initialText)
    private val drafts = PromptDraftState()
    private var observed = initialText

    fun text(): String = field.text.toString()

    fun normalText(): String = drafts.normalText(text())

    fun observe(text: String): Boolean {
        if (observed == text) return false
        observed = text
        return true
    }

    fun publish(edit: (String) -> Unit) {
        val current = text()
        if (observe(current)) edit(current)
    }

    fun answer(text: String, entering: Boolean) {
        if (entering) drafts.suspendPrompt(this.text(), field.selection.start, field.selection.end)
        if (this.text() != text) set(text)
    }

    fun resume() {
        val restored = checkNotNull(drafts.resumePrompt())
        set(restored.text, restored.start, restored.end)
    }

    fun acknowledge(sent: String): Boolean {
        if (!drafts.acknowledge(sent, text())) return false
        if (!drafts.hasSuspendedPrompt()) set("")
        return true
    }

    private fun set(text: String, start: Int = text.length, end: Int = start) {
        observed = text
        field.edit {
            replace(0, length, text)
            selection = TextRange(start.coerceIn(0, length), end.coerceIn(0, length))
        }
    }
}
