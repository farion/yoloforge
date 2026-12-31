package dev.yoloforge.mobile

/** Separate normal prompt and question-answer text without persisting either in SavedState. */
internal class PromptDraftState {
    data class TextSelection(val text: String, val start: Int, val end: Int)

    private var suspended: TextSelection? = null

    fun suspendPrompt(text: String, start: Int, end: Int) {
        if (suspended == null) suspended = TextSelection(text, start, end)
    }

    fun normalText(currentText: String): String = suspended?.text ?: currentText

    fun hasSuspendedPrompt(): Boolean = suspended != null

    fun resumePrompt(): TextSelection? = suspended.also { suspended = null }

    fun acknowledge(sent: String, currentText: String): Boolean {
        if (sent != normalText(currentText)) return false
        suspended = suspended?.copy(text = "")
        return true
    }
}
