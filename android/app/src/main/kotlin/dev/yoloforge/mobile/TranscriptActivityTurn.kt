package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** One turn's completion is observable by both Compose headers and the transitional native group. */
internal open class TranscriptActivityTurn {
    private var ended by mutableStateOf(false)
    private val listeners = ArrayList<Runnable>()

    fun running(toolRunning: Boolean): Boolean = !ended && toolRunning

    fun onComplete(listener: Runnable) {
        if (ended) listener.run() else listeners.add(listener)
    }

    fun complete() {
        if (ended) return
        ended = true
        val pending = listeners.toList()
        listeners.clear()
        pending.forEach(Runnable::run)
    }
}
