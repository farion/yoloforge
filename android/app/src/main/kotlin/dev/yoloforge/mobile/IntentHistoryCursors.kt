package dev.yoloforge.mobile

/**
 * Separate loaded windows may leave gaps. A tail refresh must preserve the remaining older
 * frontiers and never restart an already consumed page.
 */
internal class IntentHistoryCursors {
    private val seen = hashSetOf<Long>()
    private val pending = sortedSetOf<Long>()

    fun observe(requested: Long, next: Long, entries: Iterable<Long>) {
        if (requested > 0) pending.remove(requested)
        if (next > 0 && next !in seen) pending.add(next)
        seen.addAll(entries)
    }

    fun next(): Long = pending.lastOrNull() ?: 0L
}
