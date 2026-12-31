package dev.yoloforge.mobile

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ConnectionRepositoryTest {
    private class Source(
        override val endpoint: String = "https://factory.example",
        private val details: ConnectionDetails = ConnectionDetails(1, "operator"),
    ) : ConnectionDetailsSource {
        var reads = 0

        override fun read(): ConnectionDetails {
            reads++
            return details
        }
    }

    @Test
    fun presentationAndMultipleSubscriptionsDoNotReadStorageOrNetwork() = runTest {
        val source = Source()
        val repository = ConnectionRepository(StandardTestDispatcher(testScheduler))
        repository.select(source)
        repeat(5) {
            repository.present(ConnectionUiState(endpoint = source.endpoint, caption = "Verbunden"))
            repository.state.first()
        }
        assertEquals(0, source.reads)
        repository.refresh()
        assertEquals(1, source.reads)
        repeat(5) {
            repository.present(
                ConnectionUiState(endpoint = source.endpoint, caption = "Verbinde...")
            )
        }
        assertEquals(1, source.reads)
        assertEquals(1, repository.state.value.pendingCount)
        assertEquals("operator", repository.state.value.role)
    }

    @Test
    fun changingCredentialsOnSameServerClearsPrivateAccessDetails() = runTest {
        val repository = ConnectionRepository(StandardTestDispatcher(testScheduler))
        val original = Source()
        repository.select(original)
        repository.refresh()
        repository.select(Source(details = ConnectionDetails(0, "viewer")))
        assertNull(repository.state.value.role)
        assertNull(repository.state.value.pendingCount)
        repository.refresh()
        assertEquals("viewer", repository.state.value.role)
        assertEquals(0, repository.state.value.pendingCount)
    }

    @Test
    fun lateResponseFromPreviousSessionCannotReplaceNewSession() = runTest {
        val repository = ConnectionRepository(StandardTestDispatcher(testScheduler))
        val next = Source(details = ConnectionDetails(0, "viewer"))
        val previous =
            object : ConnectionDetailsSource {
                override val endpoint = next.endpoint

                override fun read(): ConnectionDetails {
                    repository.select(next)
                    return ConnectionDetails(1, "operator")
                }
            }
        repository.select(previous)
        repository.refresh()
        assertNull(repository.state.value.role)
        repository.refresh()
        assertEquals("viewer", repository.state.value.role)
    }

    @Test
    fun cancellationBeforeIoStartsPreventsReadAndPublication() = runTest {
        val source = Source()
        val repository = ConnectionRepository(StandardTestDispatcher(testScheduler))
        repository.select(source)
        val refresh = async { repository.refresh() }
        refresh.cancel()
        advanceUntilIdle()
        assertEquals(0, source.reads)
        assertNull(repository.state.value.role)
    }

    @Test
    fun logoutClearsStateAndDoesNotTriggerAnotherRead() = runTest {
        val repository = ConnectionRepository(StandardTestDispatcher(testScheduler))
        val source = Source()
        repository.select(source)
        repository.refresh()
        repository.clear()
        repository.refresh()
        assertEquals(ConnectionUiState(), repository.state.value)
        assertEquals(1, source.reads)
    }

    @Test
    fun missingOptionalAccessAndUnavailableLocalStorageDoNotBlockConnection() = runTest {
        val repository = ConnectionRepository(StandardTestDispatcher(testScheduler))
        val source = Source(details = ConnectionDetails(null, null))
        repository.select(source)
        repository.present(
            ConnectionUiState(endpoint = source.endpoint, caption = "Verbunden", active = true)
        )
        repository.refresh()
        assertTrue(repository.state.value.active)
        assertEquals("Verbunden", repository.state.value.caption)
        assertNull(repository.state.value.role)
        assertNull(repository.state.value.pendingCount)
    }
}
