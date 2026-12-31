package dev.yoloforge.mobile

/** Restoration policy is independent of Android layout and archive transport. */
internal object ChatViewportRestore {
    enum class Action {
        FOLLOW,
        ANCHOR,
        OLDER,
        OFFSET,
    }

    data class Plan(val action: Action, val key: String? = null, val offset: Int = 0)

    fun plan(saved: ChatViewportState, keys: Set<String>, hasOlder: Boolean): Plan {
        if (saved.following) return Plan(Action.FOLLOW)
        val anchor = saved.anchor ?: return Plan(Action.OFFSET, offset = saved.scrollY)
        if (anchor in keys) return Plan(Action.ANCHOR, anchor, saved.offset)
        // Streaming can replace a block while retaining the same native message.
        // Prefer that message over replaying unrelated older pages.
        val slash = anchor.lastIndexOf('/')
        if (anchor.startsWith("message/") && slash > "message/".length) {
            val prefix = anchor.substring(0, slash + 1)
            keys
                .firstOrNull { it.startsWith(prefix) }
                ?.let {
                    return Plan(Action.ANCHOR, it, saved.offset)
                }
        }
        return if (hasOlder) Plan(Action.OLDER) else Plan(Action.OFFSET, offset = saved.scrollY)
    }
}
