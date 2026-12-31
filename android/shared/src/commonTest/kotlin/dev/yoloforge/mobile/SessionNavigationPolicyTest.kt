package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue

class SessionNavigationPolicyTest {
    private fun child(
        id: String,
        title: String = id,
        status: NativeChildStatus = NativeChildStatus.Succeeded,
    ) = NativeChild(id, title, status, null, null)

    @Test
    fun nativeStatusesUseReadyWorkingAndInputColors() {
        val idle = NativeChildStatus.fromNative("idle")
        assertEquals(FactoryColors.GREEN, idle.color)
        assertEquals("Fertig", idle.label)
        assertEquals(FactoryColors.BLUE, NativeChildStatus.fromNative("working").color)
        assertEquals(FactoryColors.PURPLE, NativeChildStatus.fromNative("needs_input").color)
        assertEquals("Archiviert", NativeChildStatus.fromNative("").label)
    }

    @Test
    fun newerPagesWinByIdentityAndKeepTheDesktopOrderWithoutListingTheMainSession() {
        val selected = child("ses_two", "Selected task")
        val first =
            SessionFamilyPage("main", listOf(selected), count = 7, working = 3, next = "ses_two")
        val state = SessionFamilyNavigation().merge("root", first).select("ses_two")
        assertEquals(7, state.count)
        assertEquals(3, state.working)
        assertEquals("ses_two", state.next)

        val removed = child("ses_one", status = NativeChildStatus.Removed)
        val earlier = state.merge("root", SessionFamilyPage("main", listOf(removed)))
        assertEquals("Selected task", earlier.selectedChild?.title)
        val resumed = child("ses_two", "Renamed task", NativeChildStatus.Working)
        val updated =
            earlier.merge("root", SessionFamilyPage("main", listOf(resumed, child("main"))))
        assertEquals(listOf("ses_one", "ses_two"), updated.children.map { it.id })
        assertEquals("Renamed task", updated.selectedChild?.title)
        assertEquals(removed, updated.select("ses_one").selectedChild)
        assertEquals(2, updated.count)
        assertEquals(1, updated.working)
        assertNull(updated.next)
    }

    @Test
    fun selectionRoutesOnlyNativeQuestionsAndNeverLeaksAcrossRoots() {
        val page = SessionFamilyPage("main", listOf(child("one"), child("two")))
        val main = SessionFamilyNavigation().merge("root", page)
        val selected = main.select("two")
        assertSame(selected, selected.select("two"))
        assertTrue(selected.acceptsQuestion("two"))
        assertFalse(selected.acceptsQuestion("one"))
        assertFalse(selected.acceptsQuestion("main"))
        assertTrue(selected.select(null).acceptsQuestion("main"))

        val switched = selected.merge("another-root", SessionFamilyPage("new-main", emptyList()))
        assertNull(switched.selected)
        assertTrue(switched.children.isEmpty())
        assertTrue(switched.acceptsQuestion("new-main"))
    }

    @Test
    fun shellsKeepInventoryOrderAndExitCannotBeUndoneByAStaleOrUnrelatedResponse() {
        val running = NativeShell("sh_two", "one", "long command", "running", 1, "")
        val other = running.copy(id = "sh_one", sessionId = "main", command = "other command")
        val exited = running.copy(status = "exited", revision = 2)
        val page =
            SessionFamilyPage(
                "main",
                listOf(child("one", "First task")),
                listOf(running, running, other, exited.copy(id = "sh_three")),
            )
        val state = SessionFamilyNavigation().merge("root", page)
        assertEquals(listOf("sh_two", "sh_one"), state.shells.map { it.id })
        assertEquals("First task · long command", state.shellLabel(running))
        assertEquals("Hauptsession · other command", state.shellLabel(other))
        assertTrue(running.acceptsUpdate(exited))
        assertFalse(exited.acceptsUpdate(running))
        assertFalse(exited.acceptsUpdate(other.copy(revision = 3)))
        assertEquals(
            listOf(other),
            state.merge("root", page.copy(shells = listOf(exited, other))).shells,
        )
    }
}
