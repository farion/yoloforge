package dev.yoloforge.mobile

/** Explicit exclusive detail targets, rather than a set of competing nullable screen flags. */
internal sealed interface NavigationDestination {
    data object Home : NavigationDestination

    data object Connection : NavigationDestination

    data object AppSettings : NavigationDestination

    data object NotificationSettings : NavigationDestination

    data object LanguageSettings : NavigationDestination

    data class Editor(val ticket: String?) : NavigationDestination

    data class Archive(val command: String, val after: Long, val revision: Long?) :
        NavigationDestination

    data class Chat(val id: String) : NavigationDestination

    data class Release(val id: String) : NavigationDestination

    data class Execution(val id: String, val ticket: String?) : NavigationDestination

    data class Intent(val id: String) : NavigationDestination
}
