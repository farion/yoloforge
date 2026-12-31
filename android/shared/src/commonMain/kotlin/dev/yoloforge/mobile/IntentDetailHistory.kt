package dev.yoloforge.mobile

data class IntentHistoryEntry(
    val time: Long,
    val message: String,
    val level: String,
    val factoryOrder: String,
    val command: String,
)

data class IntentHistoryPage(val entries: List<IntentHistoryEntry>, val next: Long? = null)

data class IntentDetailHistory(
    val entries: List<IntentHistoryEntry> = emptyList(),
    val before: Long? = null,
    val loading: Boolean = false,
    val loaded: Boolean = false,
    val error: String? = null,
) {
    fun after(page: IntentHistoryPage) =
        IntentDetailHistory(entries + page.entries, page.next, loaded = true)
}
