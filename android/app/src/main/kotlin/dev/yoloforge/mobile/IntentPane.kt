package dev.yoloforge.mobile

internal enum class IntentPane {
    SESSION, INTENT, ORCHESTRATOR;

    companion object {
        @JvmStatic
        fun restore(name: String?): IntentPane = entries.firstOrNull { it.name == name } ?: SESSION
    }
}
