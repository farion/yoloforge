package dev.yoloforge.mobile

import java.io.IOException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ProjectValueMutationTest {
    @Test
    fun recreatedWindowsReuseBusyOperationsAndFactoriesRemainIsolated() = runTest {
        val registry = ProjectValueMutationsViewModel(SerialOperations(backgroundScope))
        val operation = registry.operation("factory/project\nedit/TOKEN") {}
        operation.send(JSONObject().put("value", "secret")) {}
        assertSame(operation, registry.operation("factory/project\nedit/TOKEN") {})
        registry.reloaded("factory/project")
        assertSame(operation, registry.operation("factory/project\nedit/TOKEN") {})
        assertNotSame(operation, registry.operation("other/project\nedit/TOKEN") {})
        runCurrent()
        assertTrue(operation.state.value.succeeded)
        registry.reloaded("factory/project")
        assertNotSame(operation, registry.operation("factory/project\nedit/TOKEN") {})
    }

    @Test
    fun anInterruptedMutationRequiresAnExplicitListReloadBeforeAnotherOperation() = runTest {
        val registry = ProjectValueMutationsViewModel(SerialOperations(backgroundScope))
        val operation = registry.operation("factory/project\nedit/TOKEN") {}
        operation.send(JSONObject().put("value", "secret")) { throw IOException() }
        runCurrent()
        assertSame(operation, registry.operation("factory/project\nedit/TOKEN") {})
        registry.reloaded("factory/project")
        assertNotSame(operation, registry.operation("factory/project\nedit/TOKEN") {})
    }

    @Test
    fun duplicateClicksCannotMutateAnAlreadyAcceptedBodyOrResendItsSecret() = runTest {
        val operation = ProjectValueMutation(SerialOperations(backgroundScope))
        val body = JSONObject().put("value", "ephemeral")
        var calls = 0
        operation.send(body) {
            assertEquals("ephemeral", body.getString("value"))
            calls++
        }
        operation.send(body) { fail("duplicate") }
        assertTrue(operation.state.value.busy)
        assertEquals("ephemeral", body.getString("value"))
        runCurrent()
        assertEquals(1, calls)
        assertFalse(body.has("value"))
        assertTrue(operation.state.value.succeeded)
        operation.send(JSONObject().put("value", "later")) { fail("succeeded request replayed") }
        runCurrent()
        assertEquals(1, calls)
    }

    @Test
    fun transportFailureErasesTheBodyAndBlocksAnyAutomaticOrManualResubmission() = runTest {
        val operation = ProjectValueMutation(SerialOperations(backgroundScope))
        val body = JSONObject().put("value", "secret")
        var calls = 0
        operation.send(body) {
            calls++
            throw IOException("network disconnected")
        }
        runCurrent()
        assertTrue(operation.state.value.interrupted)
        assertFalse(operation.state.value.busy)
        assertFalse(body.has("value"))
        val other = JSONObject().put("value", "must be erased")
        operation.send(other) { calls++ }
        runCurrent()
        assertEquals(1, calls)
        assertFalse(other.has("value"))
    }

    @Test
    fun explicitHttpRejectionAllowsACorrectedRequestButNeverRetriesByItself() = runTest {
        val operation = ProjectValueMutation(SerialOperations(backgroundScope))
        var calls = 0
        val body = JSONObject().put("value", "invalid")
        operation.send(body) {
            calls++
            throw Api.HttpFailure(409, "Revision geändert")
        }
        runCurrent()
        assertEquals("Revision geändert", operation.state.value.error)
        assertFalse(body.has("value"))
        assertFalse(operation.state.value.interrupted)
        runCurrent()
        assertEquals(1, calls)
        operation.send(JSONObject().put("value", "corrected")) { calls++ }
        runCurrent()
        assertEquals(2, calls)
        assertTrue(operation.state.value.succeeded)
    }

    @Test
    fun successIsPublishedOnlyAfterSecretErasureAndRequestsAreNotWrittenToStorage() = runTest {
        val body = JSONObject().put("value", "secret").put("key", "TOKEN")
        var notified = false
        val operation =
            ProjectValueMutation(SerialOperations(backgroundScope)) {
                assertFalse(body.has("value"))
                notified = true
            }
        operation.send(body) {}
        runCurrent()
        assertTrue(notified)
        assertEquals("TOKEN", body.getString("key"))
    }
}
