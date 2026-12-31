package dev.yoloforge.mobile

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class OptionalMcpPollingTest {
    @Test
    fun chatOptionsAreUsableWithoutAnyMcpStatusOrCatalogRead() {
        ArchiveHttpFixture().use { http ->
            http.reply("/v1/model-settings/setup", json = """{"managed":false}""")
            val options = DirectOptions.load(http.client, "project")
            assertEquals(1, options.models.size)
            assertTrue(options.selection("runner", 0, emptyList()).isNull("optional_mcps"))
            assertEquals(0, http.count("/v1/projects/project/mcp/local"))
            assertEquals(0, http.count("/v1/mcp/local/choices"))
        }
    }

    @Test
    fun oldServerMissingMcpRouteIsMarkedUnavailableWithoutLoadingChoices() {
        ArchiveHttpFixture().use { http ->
            http.reply("/v1/projects/project/mcp/local", 404, "{}")
            val options = DirectOptions.loadMcps(http.client, "project")
            assertFalse(options.mcpsAvailable)
            assertTrue(options.mcps.isEmpty())
            assertEquals(0, http.count("/v1/mcp/local/choices"))
        }
    }

    @Test
    fun failedOptionalReadStopsInsteadOfRetryingOrRequestingApproval() = runTest {
        var reads = 0
        val polling =
            OptionalMcpPolling(
                { true },
                {
                    reads++
                    throw java.io.IOException("unreachable")
                },
                { fail("Failed optional read was published") },
                StandardTestDispatcher(testScheduler),
            )
        polling.run()
        advanceTimeBy(60_000)
        assertEquals(1, reads)
    }

    @Test
    fun unavailableCatalogStopsWithoutARefreshLoop() = runTest {
        var reads = 0
        val polling =
            OptionalMcpPolling(
                { true },
                {
                    reads++
                    DirectOptions().apply { mcpsAvailable = false }
                },
                { fail("Unavailable catalog was published") },
                StandardTestDispatcher(testScheduler),
            )
        polling.run()
        advanceTimeBy(60_000)
        assertEquals(1, reads)
    }

    @Test
    fun closingOwnerOrCancellingLifecyclePreventsFurtherReads() = runTest {
        var reads = 0
        val polling =
            OptionalMcpPolling(
                { true },
                {
                    reads++
                    DirectOptions()
                },
                {},
                StandardTestDispatcher(testScheduler),
            )
        val job = launch { polling.run() }
        runCurrent()
        assertEquals(1, reads)
        job.cancel()
        advanceTimeBy(60_000)
        runCurrent()
        assertEquals(1, reads)
    }
}
