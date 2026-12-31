package dev.yoloforge.mobile

class RunnerActivity(var active: Int = 0, var waiting: Int = 0, var queued: Int = 0) {
    fun record(state: String, phase: String, openQuestion: Boolean) {
        when (state) {
            "pending" -> queued++
            "accepted" ->
                when (phase) {
                    "",
                    "starting",
                    "running" -> if (openQuestion) waiting++ else active++
                    "waiting_input" -> if (openQuestion) waiting++
                    "finalizing" -> active++
                }
        }
    }

    fun hasCommands() = active > 0 || waiting > 0 || queued > 0

    fun text(): String =
        buildList {
                if (active > 0) add("$active aktiv")
                if (waiting == 1) add("1 wartet auf Antwort")
                else if (waiting > 1) add("$waiting warten auf Antwort")
                if (queued > 0) add("$queued eingereiht")
            }
            .joinToString(" · ")
            .ifEmpty { "Leerlauf" }
}
