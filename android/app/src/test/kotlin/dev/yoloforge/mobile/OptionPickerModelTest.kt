package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class OptionPickerModelTest {
    private fun mcp(id: String, required: Boolean = false, name: String = id) = DirectOptions.Mcp(id, name, required)

    @Test
    fun singleChoiceKeepsUnknownSelectionUnselectedUntilAnExplicitValidChoice() {
        val source = mutableListOf("Default", "Model")
        val model = ChoicePickerModel(source, -1)
        source.clear()
        assertEquals(listOf("Default", "Model"), model.labels)
        assertFalse(model.valid())
        model.select(1)
        assertEquals(1, model.selected)
        assertTrue(model.valid())
        assertThrows(IllegalArgumentException::class.java) { model.select(2) }
        assertEquals(1, model.selected)
    }

    @Test
    fun savedIdsSurviveAnInitiallyAbsentOptionalCatalogUntilAFreshCatalogCanReconcileThem() {
        val model = McpPickerModel(emptyList(), listOf("saved", "revoked"))
        assertFalse(model.snapshot().catalogKnown)
        assertEquals(linkedSetOf("saved", "revoked"), model.selection())
        model.refresh(listOf(mcp("saved", name = "Renamed"), mcp("new")), false)
        assertEquals(setOf("saved"), model.selection())
        assertTrue(model.snapshot().catalogKnown)
        assertTrue(model.checked("saved"))
        assertFalse(model.checked("new"))
    }

    @Test
    fun requiredChoicesAreCheckedButCannotBeToggledOrWrittenAsOptionalIds() {
        val model = McpPickerModel(listOf(mcp("required", true), mcp("optional")), listOf("required"))
        assertTrue(model.checked("required"))
        assertTrue(model.selection().isEmpty())
        model.toggle("required", false)
        model.toggle("unknown", true)
        assertTrue(model.checked("required"))
        assertTrue(model.selection().isEmpty())
        model.toggle("optional", true)
        assertEquals(setOf("optional"), model.selection())
    }

    @Test
    fun refreshPreservesExplicitDeselectionAndOnlyAddsNewDefaultsWhenRequested() {
        val model = McpPickerModel(listOf(mcp("old")), listOf("old"))
        model.toggle("old", false)
        model.refresh(listOf(mcp("old"), mcp("new")), true)
        assertEquals(setOf("new"), model.selection())
        model.refresh(listOf(mcp("old"), mcp("new"), mcp("session-new")), false)
        assertEquals(setOf("new"), model.selection())
    }

    @Test
    fun grantRevocationAndOptionalToRequiredTransitionsCannotLeakIntoTheSavedSelection() {
        val model = McpPickerModel(listOf(mcp("first"), mcp("second")), listOf("second", "first"))
        model.refresh(listOf(mcp("first", true), mcp("other")), false)
        assertTrue(model.selection().isEmpty())
        assertTrue(model.checked("first"))
        model.toggle("other", true)
        assertEquals(setOf("other"), model.selection())
    }

    @Test
    fun snapshotsAreImmutableAndUnchangedCallerSetsAreNotUsedAsDialogDrafts() {
        val source = linkedSetOf("selected")
        val model = McpPickerModel(listOf(mcp("selected"), mcp("other")), source)
        val snapshot = model.snapshot()
        model.toggle("other", true)
        assertEquals(setOf("selected"), source)
        assertEquals(setOf("selected"), snapshot.selected)
        assertEquals(listOf("selected", "other"), model.selection().toList())
        assertThrows(UnsupportedOperationException::class.java) { (snapshot.selected as MutableSet<*>).clear() }
    }

    @Test
    fun commitIsOneShotAndCancelCannotBecomeASubsequentCommit() {
        val save = PickerCompletion()
        assertTrue(save.claim())
        assertFalse(save.claim())
        val cancel = PickerCompletion()
        cancel.close()
        assertFalse(cancel.claim())
    }
}
