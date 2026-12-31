package dev.yoloforge.mobile

import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class McpObservationRegistryTest {
    private class Owner : LifecycleOwner {
        override val lifecycle = LifecycleRegistry.createUnsafe(this)
    }

    @Test
    fun installationAndResumeWithoutAViewNeverReadACatalog() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        Dispatchers.setMain(dispatcher)
        val owner = Owner()
        try {
            owner.lifecycle.currentState = Lifecycle.State.CREATED
            McpObservationRegistry(owner, dispatcher)
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            runCurrent()
            val observers = owner.lifecycle.observerCount
            assertTrue(observers > 0)
            advanceTimeBy(30_000)
            runCurrent()
            // No request exists: resuming the lifecycle has no read or retry task.
            owner.lifecycle.currentState = Lifecycle.State.CREATED
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            runCurrent()
            assertEquals(observers, owner.lifecycle.observerCount)
        } finally {
            owner.lifecycle.currentState = Lifecycle.State.DESTROYED
            runCurrent()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun stopPausesOneCurrentViewAndClosingItPreventsFurtherResumes() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        Dispatchers.setMain(dispatcher)
        val owner = Owner()
        try {
            owner.lifecycle.currentState = Lifecycle.State.CREATED
            val registry = McpObservationRegistry(owner, dispatcher)
            var active = true
            var reads = 0
            registry.watch(
                { active },
                {
                    reads++
                    DirectOptions()
                },
                {},
            )
            runCurrent()
            assertEquals(0, reads)
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            runCurrent()
            assertEquals(1, reads)
            owner.lifecycle.currentState = Lifecycle.State.CREATED
            advanceTimeBy(9000)
            runCurrent()
            assertEquals(1, reads)
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            runCurrent()
            assertEquals(2, reads)
            active = false
            advanceTimeBy(3000)
            runCurrent()
            owner.lifecycle.currentState = Lifecycle.State.CREATED
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            runCurrent()
            assertEquals(2, reads)
        } finally {
            owner.lifecycle.currentState = Lifecycle.State.DESTROYED
            runCurrent()
            Dispatchers.resetMain()
        }
    }

    @Test
    fun failedOptionalViewIsRemovedRatherThanRetriedAfterResume() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        Dispatchers.setMain(dispatcher)
        val owner = Owner()
        try {
            owner.lifecycle.currentState = Lifecycle.State.CREATED
            val registry = McpObservationRegistry(owner, dispatcher)
            var reads = 0
            registry.watch(
                { true },
                {
                    reads++
                    throw java.io.IOException("unreachable")
                },
                { fail("Unexpected catalog") },
            )
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            runCurrent()
            assertEquals(1, reads)
            owner.lifecycle.currentState = Lifecycle.State.CREATED
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            advanceTimeBy(30_000)
            runCurrent()
            assertEquals(1, reads)
        } finally {
            owner.lifecycle.currentState = Lifecycle.State.DESTROYED
            runCurrent()
            Dispatchers.resetMain()
        }
    }
}
