package dev.yoloforge.mobile

/** Two distinct presses within two seconds, pinned to the displayed execution. */
internal class DoubleEscape {
    private var command = ""
    private var first = -1L

    fun reset() {
        command = ""
        first = -1L
    }

    fun armed(target: String, now: Long): Boolean {
        if (target != command || first < 0 || now < first || now - first >= 2_000) {
            reset()
            return false
        }
        return true
    }

    fun press(target: String, now: Long): Boolean {
        val interrupt = armed(target, now)
        reset()
        if (!interrupt) {
            command = target
            first = now
        }
        return interrupt
    }
}
