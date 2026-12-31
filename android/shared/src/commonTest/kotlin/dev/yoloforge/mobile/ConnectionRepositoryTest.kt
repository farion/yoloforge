package dev.yoloforge.mobile

import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.job
import kotlinx.coroutines.launch

class ConnectionRepositoryTest {
    private val scope = CoroutineScope(Dispatchers.Unconfined)
    private val repository = ConnectionRepository(scope)
    private val connected =
        ConnectionUiState(
            endpoint = "https://factory.example",
            caption = "Verbunden",
            active = true,
            internet = true,
        )
    private val operator = ConnectionDetails(1, "operator")
    private val viewer = ConnectionDetails(0, "viewer")

    private inner class Source(
        override val endpoint: String = connected.endpoint,
        val answer: suspend () -> ConnectionDetails = { operator },
    ) : ConnectionDetailsSource {
        var reads = 0

        override suspend fun load(): ConnectionDetails {
            reads++
            return answer()
        }
    }

    @Test
    fun disconnectedStateUsesNeutralForeground() {
        assertEquals(0xffadb4c0.toInt(), repository.state.value.color)
    }

    @Test
    fun presentationAndMultipleSubscriptionsDoNotReadStorageOrNetwork() {
        val source = Source()
        val observations = mutableListOf<ConnectionUiState>()
        repeat(5) {
            repository.present(connected, source, online = true)
            scope.launch { observations.add(repository.state.first()) }
        }
        assertEquals(List(5) { connected }, observations)
        assertEquals(0, source.reads)
        repository.refreshDetails()
        repository.present(connected.copy(serverVersion = "2"), source, online = true)
        assertEquals(1, source.reads)
        assertEquals(
            connected.copy(serverVersion = "2", pendingCount = 1, role = "operator"),
            repository.state.value,
        )
    }

    @Test
    fun changingCredentialsOnSameServerClearsPrivateAccessDetailsBeforeNextRead() {
        repository.present(connected, Source(), online = true)
        repository.refreshDetails()
        assertEquals("operator", repository.state.value.role)
        val next = Source { viewer }
        repository.present(connected, next, online = true)
        assertEquals(connected, repository.state.value)
        assertEquals(0, next.reads)
        repository.refreshDetails()
        assertEquals(connected.copy(role = "viewer", pendingCount = 0), repository.state.value)
    }

    @Test
    fun concurrentProbesShareOneReadAndLateResultsCannotReplaceNewSession() {
        lateinit var late: Continuation<ConnectionDetails>
        val original = Source { suspendCoroutine { late = it } }
        repository.present(connected, original, online = true)
        repeat(3) { repository.refreshDetails() }
        assertEquals(1, original.reads)
        repository.present(connected, Source { viewer }, online = true)
        assertTrue(late.context.job.isCancelled)
        repository.refreshDetails()
        late.resume(operator)
        assertEquals(connected.copy(role = "viewer", pendingCount = 0), repository.state.value)
    }

    @Test
    fun cancelledOwnerStartsNoRead() {
        val source = Source()
        repository.present(connected, source, online = true)
        scope.cancel()
        repository.refreshDetails()
        assertEquals(0, source.reads)
        assertEquals(connected, repository.state.value)
    }

    @Test
    fun logoutDiscardsInFlightReadAndStopsFurtherProbes() {
        lateinit var late: Continuation<ConnectionDetails>
        val source = Source { suspendCoroutine { late = it } }
        repository.present(connected, source, online = true)
        repository.refreshDetails()
        repository.clear()
        assertTrue(late.context.job.isCancelled)
        late.resume(operator)
        repository.refreshDetails()
        assertEquals(ConnectionUiState(), repository.state.value)
        assertEquals(1, source.reads)
    }

    @Test
    fun offlineRetryKeepsCachedDetailsButCancelsRefreshEvenAcrossReconnect() {
        lateinit var late: Continuation<ConnectionDetails>
        var initial = true
        val source = Source { if (initial) operator else suspendCoroutine { late = it } }
        repository.present(connected, source, online = true)
        repository.refreshDetails()
        initial = false
        repository.refreshDetails()
        val retry = connected.copy(caption = "Verbinde...")
        repository.present(retry, source, online = false)
        assertTrue(late.context.job.isCancelled)
        repository.refreshDetails()
        assertEquals(2, source.reads)
        assertEquals(
            retry.copy(internet = false, role = "operator", pendingCount = 1),
            repository.state.value,
        )
        repository.present(connected, source, online = true)
        late.resume(viewer)
        assertEquals(connected.copy(role = "operator", pendingCount = 1), repository.state.value)
        repository.refreshDetails()
        assertEquals(3, source.reads)
        late.resume(viewer)
        assertEquals("viewer", repository.state.value.role)
    }

    @Test
    fun offlineEndpointChangeDropsOldDetailsAndRejectsMismatchedSource() {
        val source = Source()
        repository.present(connected, source, online = true)
        repository.refreshDetails()
        val offline = ConnectionUiState(endpoint = "https://other.example")
        repository.present(offline, source, online = false)
        assertEquals(offline, repository.state.value)
        assertFalse(repository.state.value.active)
        repository.present(connected.copy(endpoint = offline.endpoint), source, online = true)
        repository.refreshDetails()
        assertEquals(1, source.reads)
        assertNull(repository.state.value.role)
    }

    @Test
    fun missingOptionalAccessAndUnavailableLocalStorageDoNotBlockConnection() {
        repository.present(connected, Source { ConnectionDetails(null, null) }, online = true)
        repository.refreshDetails()
        assertEquals(connected, repository.state.value)
    }
}
