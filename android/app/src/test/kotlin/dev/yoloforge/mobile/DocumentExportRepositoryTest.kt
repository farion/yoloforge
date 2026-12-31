package dev.yoloforge.mobile

import java.io.ByteArrayOutputStream
import java.io.IOException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class DocumentExportRepositoryTest {
    private class Stream : ByteArrayOutputStream() {
        var closed = false

        override fun close() {
            closed = true
            super.close()
        }
    }

    @Test
    fun exportWritesExactUtf8AndClosesItsStream() {
        val out = Stream()
        DocumentExportRepository { out }.write { it.write("ä\n**literal**\n") }
        assertEquals("ä\n**literal**\n", out.toString("UTF-8"))
        assertTrue(out.closed)
    }

    @Test
    fun binaryExportPreservesOriginalBytesAndClosesItsStream() = runTest {
        val model = LogExportState(SerialOperations(backgroundScope))
        val out = Stream()
        val bytes = byteArrayOf(0, -1, -128, 13, 10, 42)
        model.saveBinary({ out }) { it.write(bytes) }
        runCurrent()
        assertArrayEquals(bytes, out.toByteArray())
        assertTrue(out.closed)
    }

    @Test
    fun failedWritingAlsoClosesTheStreamAndMissingProvidersFailExplicitly() {
        val out = Stream()
        assertThrows(IOException::class.java) {
            DocumentExportRepository { out }.write { throw IOException("disk full") }
        }
        assertTrue(out.closed)
        assertThrows(IOException::class.java) { DocumentExportRepository { null }.write {} }
    }

    @Test
    fun completionSurvivesACollectorReplacementAndIsConsumedOnlyOnceWithoutRepeatingTheWrite() =
        runTest {
            val model = LogExportState(SerialOperations(backgroundScope))
            var writes = 0
            model.save(DocumentExportRepository { Stream() }) {
                writes++
                it.write("snapshot")
            }
            runCurrent()
            assertEquals(1, writes)
            val results = ArrayList<DocumentExportCompletion>()
            val old = backgroundScope.launch { model.results.collect { results.add(it) } }
            runCurrent()
            old.cancel()
            backgroundScope.launch { model.results.collect { results.add(it) } }
            runCurrent()
            assertEquals(listOf(DocumentExportCompletion(DocumentExportResult.SAVED)), results)
            assertEquals(1, writes)
        }

    @Test
    fun providerFailureProducesOneFailureAndDoesNotPoisonTheNextExport() = runTest {
        val model = LogExportState(SerialOperations(backgroundScope))
        val results = ArrayList<DocumentExportCompletion>()
        backgroundScope.launch { model.results.collect { results.add(it) } }
        model.save(DocumentExportRepository { throw SecurityException("permission revoked") }) {}
        model.save(DocumentExportRepository { Stream() }) { it.write("next") }
        runCurrent()
        assertEquals(
            listOf(DocumentExportResult.FAILED, DocumentExportResult.SAVED),
            results.map { it.result },
        )
    }
}
