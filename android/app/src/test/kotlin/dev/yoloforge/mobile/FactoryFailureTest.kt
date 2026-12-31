package dev.yoloforge.mobile

import java.io.IOException
import java.net.SocketTimeoutException
import org.junit.Assert.*
import org.junit.Test

class FactoryFailureTest {
    @Test
    fun everyHttpClientErrorRemainsHttpInMessagesAndConnectionLogs() {
        for (status in 400..499) {
            val message = factoryFailureMessage(Api.HttpFailure(status))
            assertEquals("Factory HTTP $status", message)
            for (wasOnline in listOf(false, true)) {
                val log = factoryConnectionFailureLog(wasOnline, "HTTP $status")
                assertEquals("Factory-Anfrage fehlgeschlagen: HTTP $status", log)
                assertFalse(log.contains("Verbindung"))
                assertFalse(log.contains("erreichbar"))
                for (connecting in listOf(false, true)) {
                    assertEquals(
                        "Factory HTTP $status",
                        factoryOfflineCaption(connecting, "HTTP $status"),
                    )
                }
            }
        }
    }

    @Test
    fun responseTimeoutAndInvalidResponseAreNotUnreachable() {
        assertTrue(factoryFailureMessage(SocketTimeoutException()).startsWith("Zeitüberschreitung"))
        assertTrue(
            factoryFailureMessage(IOException()).startsWith("Factory-Verbindung fehlgeschlagen")
        )
        assertTrue(factoryFailureMessage(IllegalArgumentException()).startsWith("Factory-Antwort"))
        assertEquals("Factory HTTP 503", factoryFailureMessage(Api.HttpFailure(503)))
    }
}
