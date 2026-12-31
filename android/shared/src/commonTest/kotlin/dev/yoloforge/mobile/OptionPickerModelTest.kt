package dev.yoloforge.mobile

import kotlin.test.*

class OptionPickerModelTest {
    @Test
    fun emptyCatalogRevokesSavedIdsWithoutChangingTheAlreadyDisplayedSnapshot() {
        val model = McpPickerModel(emptyList(), listOf("saved"))
        val pending = model.snapshot()
        model.refresh(emptyList(), selectNewDefaults = true)
        assertTrue(model.snapshot().catalogKnown)
        assertTrue(model.selection().isEmpty())
        assertFalse(pending.catalogKnown)
        assertEquals(setOf("saved"), pending.selected)
    }

    @Test
    fun selectionSurvivesReorderingAndDuplicateDisplayNamesById() {
        val first = mcp("alpha", name = "Server")
        val second = mcp("beta", name = "Server")
        val model = McpPickerModel(listOf(first, second), emptySet())
        model.toggle("beta", true)
        model.refresh(listOf(second, first), selectNewDefaults = true)
        assertEquals(setOf("beta"), model.selection())
        assertEquals(listOf(second, first), model.snapshot().choices)
    }

    private fun mcp(id: String, required: Boolean = false, name: String = id) =
        McpChoice(id, name, required)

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
        assertFailsWith<IllegalArgumentException> { model.select(2) }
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
        val state = model.snapshot()
        assertTrue(state.checked(state.choices.first()))
        assertFalse(state.checked(state.choices.last()))
    }

    @Test
    fun requiredChoicesAreCheckedButCannotBeToggledOrWrittenAsOptionalIds() {
        val model =
            McpPickerModel(listOf(mcp("required", true), mcp("optional")), listOf("required"))
        assertTrue(model.snapshot().checked(model.choices.first()))
        assertTrue(model.selection().isEmpty())
        model.toggle("required", false)
        model.toggle("unknown", true)
        assertTrue(model.snapshot().checked(model.choices.first()))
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
        assertTrue(model.snapshot().checked(model.choices.first()))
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
        val exposed = snapshot.selected
        if (exposed is MutableSet<*>)
            assertFailsWith<UnsupportedOperationException> { exposed.clear() }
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
