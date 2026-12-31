package dev.yoloforge.mobile

import java.io.StringWriter
import org.junit.Assert.*
import org.junit.Test

class AppLogPersistenceTest {
    @Test
    fun restoredAppLogsAreExportedWithoutAFactoryConnectionAndAreNotWrittenAgain() {
        val persisted = ArrayList<ComponentLog.Entry>()
        val first = ComponentLog(persisted::add)
        first.gui("Verbindung zur Factory hergestellt.")
        first.gui("GET /v1/projects · HTTP 503")
        val restored =
            persisted.mapIndexed { index, row ->
                row.copy(sequence = index.toLong() - persisted.size)
            }
        val newWrites = ArrayList<ComponentLog.Entry>()
        val reopened = ComponentLog(newWrites::add)
        reopened.restoreGui(restored)
        reopened.selected = ComponentLog.GUI
        val output = StringWriter()
        reopened.export(false).writeTo(output)
        assertTrue(output.toString().contains("[GUI]  GET /v1/projects · HTTP 503"))
        assertTrue(output.toString().contains("Verbindung zur Factory hergestellt."))
        assertTrue(newWrites.isEmpty())
        assertEquals("/v1/events/history", reopened.latestPath())
    }

    @Test
    fun startupReadDoesNotLoseNewMessagesOrRepublishFactoryHistoryAfterSignIn() {
        val writes = ArrayList<ComponentLog.Entry>()
        val log = ComponentLog(writes::add)
        log.gui("current")
        val signedIn = ComponentLog(log)
        signedIn.restoreGui(
            listOf(
                ComponentLog.Entry(1, ComponentLog.GUI, "old", -1, "log.message"),
                ComponentLog.Entry(2, ComponentLog.GUI, "previous", 0, "log.message"),
            )
        )
        signedIn.gui("after sign-in")
        assertEquals(
            listOf("after sign-in", "current", "previous", "old"),
            signedIn.entries().map { it.message },
        )
        assertEquals(listOf("current", "after sign-in"), writes.map { it.message })
    }

    @Test
    fun retentionKeepsTheNewestTwoThousandMessagesAndBoundsEachMessage() {
        val log = ComponentLog()
        repeat(ComponentLog.LOCAL_LIMIT + 10) { log.gui("line-$it") }
        assertEquals(ComponentLog.LOCAL_LIMIT, log.entries().size)
        assertEquals("line-2009", log.entries().first().message)
        assertEquals("line-10", log.entries().last().message)
        log.gui("x".repeat(10_000))
        assertEquals(4096, log.entries().first().message.length)
        log.restoreGui(
            listOf(ComponentLog.Entry(1, ComponentLog.GUI, "too old", -1, "log.message"))
        )
        assertEquals(ComponentLog.LOCAL_LIMIT, log.entries().size)
        assertFalse(log.entries().any { it.message == "too old" })
    }

    @Test
    fun credentialsAreRedactedBeforePersistenceAndUnchangedExports() {
        val writes = ArrayList<ComponentLog.Entry>()
        val log = ComponentLog(writes::add)
        val secrets =
            listOf(
                "private-bearer",
                "private-password",
                "private-token",
                "private-cookie",
                "private-user",
            )
        log.gui(
            "Bearer private-bearer password=\"private-password\" token=private-token\n" +
                "Cookie: private-cookie; session=private-session\nhttps://private-user:pass@factory.test"
        )
        val output = StringWriter()
        log.export(false).writeTo(output)
        for (secret in secrets) {
            assertFalse(secret, writes.single().message.contains(secret))
            assertFalse(secret, output.toString().contains(secret))
        }
        assertTrue(output.toString().contains("[redacted]"))
        assertTrue(output.toString().contains("factory.test"))
        assertFalse(output.toString().contains("private-session"))
    }

    @Test
    fun activeCredentialsAreRemovedEvenWhenAnErrorDoesNotLabelThem() {
        val writes = ArrayList<ComponentLog.Entry>()
        val log = ComponentLog(writes::add)
        log.gui(
            "Server rejected unlabelled-credential-value",
            "unlabelled-credential-value",
            null,
            "",
        )
        assertEquals("Server rejected [redacted]", writes.single().message)
        assertEquals(writes.single().message, log.entries().single().message)
    }
}
