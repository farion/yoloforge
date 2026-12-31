package dev.yoloforge.mobile

/** Pending navigation restoration, separate from active editors and never containing draft text. */
internal class ActivityRestoration {
    var endpoint: String? = null
    var editor: String? = null
    var compose = false
    var conversation = false
    var pane = IntentPane.SESSION
    var integrator = false

    fun restore(snapshot: NavigationSnapshot) {
        endpoint = snapshot.endpoint
        val destination = snapshot.destination as? NavigationDestination.Editor
        editor = destination?.ticket
        compose = destination != null
        conversation = snapshot.restoreConversation
        pane = snapshot.sessionPane
        integrator = snapshot.sessionIntegrator
    }

    fun resetEditor() {
        compose = false
        editor = null
    }

    fun clear() {
        endpoint = null
        resetEditor()
        conversation = false
        pane = IntentPane.SESSION
        integrator = false
    }

    fun endpointChanged(current: String): Boolean = endpoint != null && endpoint != current

    fun takeEditor(): String? = editor.also { resetEditor() }

    fun takeConversation(): RestoredConversation {
        val target = RestoredConversation(pane, integrator)
        conversation = false
        pane = IntentPane.SESSION
        integrator = false
        return target
    }
}

internal data class RestoredConversation(val pane: IntentPane, val integrator: Boolean)
