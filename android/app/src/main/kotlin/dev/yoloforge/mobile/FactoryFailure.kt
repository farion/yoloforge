package dev.yoloforge.mobile

import java.io.IOException
import java.net.SocketTimeoutException

/** HTTP rejection, response deadline and transport failure are distinct facts. */
internal fun factoryFailureMessage(failure: Exception): String =
    when (failure) {
        is Api.HttpFailure -> "Factory HTTP ${failure.status}"
        is SocketTimeoutException -> "Zeitüberschreitung beim Laden der Factory-Antwort."
        is IOException -> "Factory-Verbindung fehlgeschlagen (${failure.javaClass.simpleName})."
        else -> "Factory-Antwort konnte nicht verarbeitet werden (${failure.javaClass.simpleName})."
    }

internal fun factoryConnectionFailureLog(wasOnline: Boolean, reason: String?): String =
    if (reason?.startsWith("HTTP ") == true) {
        "Factory-Anfrage fehlgeschlagen: $reason"
    } else {
        (if (wasOnline) "Factory-Verbindung unterbrochen"
        else "Factory-Verbindungsaufbau fehlgeschlagen") +
            (if (reason == null) "." else ": $reason")
    }

internal fun factoryOfflineCaption(connecting: Boolean, reason: String?): String =
    if (reason?.startsWith("HTTP ") == true) "Factory $reason"
    else if (connecting) "Verbinde..." else "Nicht verbunden"
