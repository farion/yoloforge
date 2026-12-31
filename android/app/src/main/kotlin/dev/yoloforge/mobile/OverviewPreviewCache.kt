package dev.yoloforge.mobile

/** Keep the last preview visible while a newer snapshot's transcript is loading. */
internal class OverviewPreviewCache<T> {
    private val values = HashMap<String, T>()
    private val fresh = HashSet<String>()

    fun get(id: String): T? = values[id]

    fun isFresh(id: String): Boolean = id in fresh

    fun put(id: String, value: T) {
        values[id] = value
        fresh.add(id)
    }

    fun invalidate(commands: Set<String>) {
        values.keys.retainAll(commands)
        fresh.clear()
    }

    fun clear() {
        values.clear()
        fresh.clear()
    }
}
