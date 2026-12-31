package dev.yoloforge.mobile

import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.withContext
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ProjectValuesViewModelTest {
    @Test
    fun aCompletedMutationRefreshesOnlyItsStillOpenFactoryAndProject() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = ProjectValuesViewModel()
            var reads = 0
            model.load(
                {
                    reads++
                    JSONObject()
                },
                "factory/project",
            )
            runCurrent()
            model.mutationCompleted("other/project")
            runCurrent()
            assertEquals(1, reads)
            model.mutationCompleted("factory/project")
            runCurrent()
            assertEquals(2, reads)
            model.close()
            model.mutationCompleted("factory/project")
            runCurrent()
            assertEquals(2, reads)
            assertEquals(ProjectValuesState.Idle, model.state.value)
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun onlyExplicitLoadAndRetryReadDataAndFailureDoesNotLoop() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = ProjectValuesViewModel()
            var reads = 0
            assertEquals(ProjectValuesState.Idle, model.state.value)
            assertEquals(0, reads)
            model.load {
                reads++
                throw IOException("offline")
            }
            assertEquals(ProjectValuesState.Loading, model.state.value)
            runCurrent()
            assertEquals(1, reads)
            assertEquals(ProjectValuesState.Failed, model.state.value)
            runCurrent()
            assertEquals(1, reads)
            val data = JSONObject().put("entries", org.json.JSONArray())
            model.load {
                reads++
                data
            }
            runCurrent()
            assertEquals(2, reads)
            assertSame(data, (model.state.value as ProjectValuesState.Ready).data)
            model.close()
            assertEquals(ProjectValuesState.Idle, model.state.value)
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun aSupersededReadCannotReplaceTheNextProjectsData() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = ProjectValuesViewModel()
            val old = CompletableDeferred<JSONObject>()
            model.load { withContext(NonCancellable) { old.await() } }
            runCurrent()
            val next = JSONObject().put("scope", "next")
            model.load { next }
            runCurrent()
            old.complete(JSONObject().put("scope", "old"))
            runCurrent()
            assertSame(next, (model.state.value as ProjectValuesState.Ready).data)
            model.close()
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun leavingThePageClearsVolatileDataAndRejectsLateCompletion() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = ProjectValuesViewModel()
            val pending = CompletableDeferred<JSONObject>()
            model.load { withContext(NonCancellable) { pending.await() } }
            runCurrent()
            model.close()
            pending.complete(JSONObject().put("value", "must-not-reappear"))
            runCurrent()
            assertEquals(ProjectValuesState.Idle, model.state.value)
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun repositoryRunsItsBlockingReaderOffTheCallingThread() = runTest {
        val caller = Thread.currentThread()
        val repository = ProjectValuesRepository {
            assertNotSame(caller, Thread.currentThread())
            JSONObject().put("ready", true)
        }
        assertTrue(repository.load().getBoolean("ready"))
    }
}
