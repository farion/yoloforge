package dev.yoloforge.mobile

import androidx.compose.ui.geometry.Rect
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class OverviewRelationsTest {
    private fun intent(id: String, parents: List<String> = emptyList(), movable: Boolean = true) =
        OverviewRelationIntent(id, "Title $id", parents, movable, 1, 0)

    @Test
    fun selectionIncludesOnlyDirectPrerequisitesAndDependents() {
        val intents =
            listOf(
                intent("a"),
                intent("b", listOf("a")),
                intent("c", listOf("b")),
                intent("d", listOf("c")),
            )
        val selected = OverviewRelations.direct(intents, "b")
        assertEquals(listOf("a", "c"), selected.map { it.intent.id })
        assertEquals(listOf(true, false), selected.map { it.prerequisite })
        assertEquals(emptyList(), OverviewRelations.direct(intents, null))
        assertEquals(listOf("a"), intents[1].prerequisites)
    }

    @Test
    fun waitingOrderMatchesDesktopAndDoesNotIncludeRunningIntents() {
        val intents =
            listOf(
                intent("a"),
                intent("b", listOf("a")),
                intent("running", movable = false),
                intent("c"),
            )
        val waiting = OverviewRelations.waiting(intents, listOf("b", "running", "a"))
        assertEquals(listOf("b", "a", "c"), waiting)
        assertEquals("b", OverviewRelations.moveBefore(waiting, "a", false))
        assertEquals(null, OverviewRelations.moveBefore(waiting, "a", true))
        assertEquals(listOf("a"), intents[1].prerequisites)
    }

    @Test
    fun edgeDetectionChangesWithScrollingWithoutRequestingNavigation() {
        val viewport = Rect(0f, 0f, 300f, 500f)
        assertTrue(OverviewRelations.visible(Rect(10f, 20f, 290f, 100f), viewport))
        assertFalse(OverviewRelations.visible(Rect(10f, 510f, 290f, 600f), viewport))
        assertFalse(OverviewRelations.visible(null, viewport))
        assertTrue(OverviewRelations.visible(Rect(10f, -40f, 290f, 50f), viewport))
    }
}
