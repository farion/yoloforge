package dev.yoloforge.mobile

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ArchiveExportRepositoryTest {
    @get:Rule val folder = TemporaryFolder()

    private class Store(var pending: JSONObject?) : RecordStore {
        override fun get(name: String) = pending

        override fun put(name: String, value: JSONObject?) {
            pending = value
        }
    }

    private fun pending(id: String) =
        JSONObject()
            .put("base", "factory")
            .put("export_id", id)
            .put("file", JSONObject().put("status", "stored_blob"))

    private fun file(): File = folder.newFile().apply { writeBytes(byteArrayOf(0, 1, 2, -1)) }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun duplicateActivityResultsCannotWriteTheSameAcceptedExportTwice() = runTest {
        val request = pending("one")
        val file = file()
        var opens = 0
        val repository =
            ArchiveExportRepository(
                Store(request),
                "factory",
                request,
                { file },
                {
                    opens++
                    ByteArrayOutputStream()
                },
            )
        val model = LogExportState(SerialOperations(backgroundScope))
        model.saveArchive(repository)
        model.saveArchive(repository)
        runCurrent()
        model.saveArchive(repository)
        runCurrent()
        assertEquals(1, opens)
        assertFalse(file.exists())
    }

    @Test
    fun successfulStoredExportKeepsExactBytesDeletesTheTemporaryFileAndConsumesOnlyItsOwnChooser() {
        val request = pending("first")
        val store = Store(request)
        val file = file()
        val out = ByteArrayOutputStream()
        ArchiveExportRepository(store, "factory", request, { file }, { out }).write()
        assertArrayEquals(byteArrayOf(0, 1, 2, -1), out.toByteArray())
        assertFalse(file.exists())
        assertNull(store.pending)
    }

    @Test
    fun newerChooserStateCannotBeDeletedByAnOlderExportReceipt() {
        val first = pending("first")
        val next = pending("next")
        val store = Store(first)
        val file = file()
        ArchiveExportRepository(
                store,
                "factory",
                first,
                { file },
                {
                    store.pending = next
                    ByteArrayOutputStream()
                },
            )
            .write()
        assertSame(next, store.pending)
        assertFalse(file.exists())
    }

    @Test
    fun failedOutputRetainsChooserStateAndStillDeletesDownloadedContent() {
        val request = pending("first")
        val store = Store(request)
        val file = file()
        assertThrows(IOException::class.java) {
            ArchiveExportRepository(store, "factory", request, { file }, { null }).write()
        }
        assertFalse(file.exists())
        assertSame(request, store.pending)
    }

    @Test
    fun anotherFactoryIsRejectedBeforeAnyDownloadOrDestinationIsOpened() {
        val request = pending("first")
        assertThrows(IOException::class.java) {
            ArchiveExportRepository(
                    Store(request),
                    "other",
                    request,
                    { error("Must not download") },
                    { error("Must not open") },
                )
                .write()
        }
    }
}
