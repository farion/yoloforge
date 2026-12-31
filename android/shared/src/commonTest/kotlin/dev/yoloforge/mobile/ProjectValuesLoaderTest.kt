package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertSame
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancel
import kotlinx.coroutines.withContext

class ProjectValuesLoaderTest {
    private fun checkLoad(check: (ProjectValuesLoader) -> Unit) {
        val scope = CoroutineScope(Dispatchers.Unconfined)
        try {
            check(ProjectValuesLoader(scope))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aCompletedMutationRefreshesOnlyItsStillOpenFactoryAndProject() = checkLoad { model ->
        var reads = 0
        model.load(
            {
                reads++
                ProjectValuesData()
            },
            "factory/project",
        )
        model.mutationCompleted("other/project")
        assertEquals(1, reads)
        model.mutationCompleted("factory/project")
        assertEquals(2, reads)
        model.close()
        model.mutationCompleted("factory/project")
        assertEquals(2, reads)
        assertEquals(ProjectValuesState.Idle, model.state.value)
    }

    @Test
    fun onlyExplicitLoadAndRetryReadDataAndFailureDoesNotLoop() = checkLoad { model ->
        var reads = 0
        assertEquals(ProjectValuesState.Idle, model.state.value)
        val failed = CompletableDeferred<ProjectValuesData>()
        model.load({
            reads++
            failed.await()
        })
        assertEquals(ProjectValuesState.Loading, model.state.value)
        failed.completeExceptionally(IllegalStateException("offline"))
        assertEquals(ProjectValuesState.Failed, model.state.value)
        assertEquals(1, reads)
        val data = ProjectValuesData()
        model.load({
            reads++
            data
        })
        assertEquals(2, reads)
        assertSame(data, (model.state.value as ProjectValuesState.Ready).data)
        model.close()
        assertEquals(ProjectValuesState.Idle, model.state.value)
    }

    @Test
    fun aSupersededReadCannotReplaceTheNextProjectsData() = checkLoad { model ->
        val old = CompletableDeferred<ProjectValuesData>()
        model.load({ withContext(NonCancellable) { old.await() } })
        val next = ProjectValuesData(catalog = ProjectValueGrants(workflows = listOf("next")))
        model.load({ next })
        old.complete(ProjectValuesData(catalog = ProjectValueGrants(workflows = listOf("old"))))
        assertSame(next, (model.state.value as ProjectValuesState.Ready).data)
        model.close()
    }

    @Test
    fun leavingThePageClearsVolatileDataAndRejectsLateCompletion() = checkLoad { model ->
        val pending = CompletableDeferred<ProjectValuesData>()
        model.load({ withContext(NonCancellable) { pending.await() } })
        model.close()
        pending.complete(ProjectValuesData())
        assertEquals(ProjectValuesState.Idle, model.state.value)
    }
}
