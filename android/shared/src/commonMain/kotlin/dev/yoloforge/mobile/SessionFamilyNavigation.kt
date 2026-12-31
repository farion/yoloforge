package dev.yoloforge.mobile

enum class NativeChildStatus(val label: String, val color: Int) {
    Working("Arbeitet", FactoryColors.BLUE),
    NeedsInput("Antwort benötigt", FactoryColors.PURPLE),
    Succeeded("Abgeschlossen", FactoryColors.GREEN),
    Failed("Fehlgeschlagen", FactoryColors.RED),
    Interrupted("Unterbrochen", FactoryColors.MUTED),
    Idle("Fertig", FactoryColors.GREEN),
    Removed("Native Session entfernt", FactoryColors.MUTED),
    Archived("Archiviert", FactoryColors.MUTED);

    companion object {
        fun fromNative(status: String) =
            when (status) {
                "working" -> Working
                "needs_input" -> NeedsInput
                "succeeded" -> Succeeded
                "failed" -> Failed
                "interrupted" -> Interrupted
                "idle" -> Idle
                "removed" -> Removed
                else -> Archived
            }
    }
}

/** Identity-based roster; archive completion is never a native activity flag. */
data class NativeChild(
    val id: String,
    val title: String,
    val status: NativeChildStatus,
    val started: Long?,
    val ended: Long?,
) {
    val working
        get() = status == NativeChildStatus.Working
}

data class NativeShell(
    val id: String,
    val sessionId: String,
    val command: String,
    val status: String,
    val revision: Long,
    val output: String,
) {
    fun acceptsUpdate(shell: NativeShell) = shell.id == id && shell.revision >= revision
}

data class SessionFamilyPage(
    val mainSession: String,
    val children: List<NativeChild>,
    val shells: List<NativeShell> = emptyList(),
    val count: Int? = null,
    val working: Int? = null,
    val next: String? = null,
)

data class SessionFamilyNavigation(
    val root: String = "",
    val mainSession: String = "",
    val children: List<NativeChild> = emptyList(),
    val shells: List<NativeShell> = emptyList(),
    val count: Int = 0,
    val working: Int = 0,
    val selected: String? = null,
    val next: String? = null,
) {
    val selectedChild
        get() = children.firstOrNull { it.id == selected }

    fun select(id: String?) = if (selected == id) this else copy(selected = id)

    fun acceptsQuestion(sessionId: String) = sessionId == (selected ?: mainSession)

    fun merge(root: String, page: SessionFamilyPage): SessionFamilyNavigation {
        val sameRoot = this.root == root
        val distinct =
            ((if (sameRoot) children else emptyList()) + page.children)
                .associateBy { it.id }
                .values
                .filter { it.id != page.mainSession }
                .sortedBy { it.id }
        return SessionFamilyNavigation(
            root,
            page.mainSession,
            distinct,
            page.shells.filter { it.status == "running" }.distinctBy { it.id },
            page.count ?: distinct.size,
            page.working ?: distinct.count { it.working },
            selected.takeIf { sameRoot },
            page.next,
        )
    }

    internal fun shellLabel(shell: NativeShell): String {
        val origin = children.firstOrNull { it.id == shell.sessionId }?.title ?: MAIN_SESSION_TITLE
        return "$origin · ${shell.command}"
    }
}

internal const val MAIN_SESSION_TITLE = "Hauptsession"
