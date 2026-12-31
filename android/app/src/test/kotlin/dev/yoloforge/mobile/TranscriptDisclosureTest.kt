package dev.yoloforge.mobile

import androidx.compose.ui.text.AnnotatedString
import org.junit.Assert.*
import org.junit.Test

class TranscriptDisclosureTest {
    @Test
    fun newGroupsAreClosedAndGrowthRetainsTheReadersChoice() {
        val saved = mutableSetOf<String>()
        val first = TranscriptDisclosureExpansion(saved, listOf("a"))
        assertFalse(first.open)
        first.toggle()
        val grown = TranscriptDisclosureExpansion(saved, listOf("older", "a", "new"))
        assertTrue(grown.open)
        assertEquals(setOf("older", "a", "new"), saved)
        assertTrue(TranscriptDisclosureExpansion(saved, listOf("new")).open)
        grown.toggle()
        assertFalse(TranscriptDisclosureExpansion(saved, listOf("older", "a", "new", "next")).open)
    }

    @Test
    fun toolGroupHeaderNeverUsesAResultIcon() {
        val state =
            TranscriptDisclosureState(
                AnnotatedString("1 Tool"),
                false,
                false,
                false,
                null,
                "",
                activityGroup = true,
            )
        assertEquals(R.drawable.ic_plus, AndroidTranscriptPlatform.drawable(state.icon))
        assertEquals(state.icon, state.copy(active = true).icon)
        assertEquals(
            R.drawable.ic_minus,
            AndroidTranscriptPlatform.drawable(state.copy(open = true).icon),
        )
        for (result in listOf(-1, 1, 2)) {
            assertEquals(state.icon, state.copy(result = result).icon)
            assertEquals(FactoryStyle.MUTED, state.copy(result = result).iconColor)
        }
    }

    @Test
    fun anySavedActivityRestoresTheWholeGroupAndToggleUpdatesOnlyItsStableKeys() {
        val saved = mutableSetOf("activity/second", "unrelated")
        val expansion =
            TranscriptDisclosureExpansion(saved, listOf("activity/first", "activity/second"))
        assertTrue(expansion.open)
        assertFalse(expansion.toggle())
        assertEquals(setOf("unrelated"), saved)
        assertTrue(expansion.toggle())
        assertEquals(setOf("unrelated", "activity/first", "activity/second"), saved)
        assertTrue(
            TranscriptDisclosureExpansion(saved, listOf("activity/first", "activity/second")).open
        )
    }

    @Test
    fun factoryDisclosureUsesItsOriginalKeyWithoutAddingActivityPrefixes() {
        val saved = mutableSetOf<String>()
        val expansion = TranscriptDisclosureExpansion(saved, listOf("message/native-user/0"))
        assertFalse(expansion.open)
        expansion.toggle()
        assertEquals(setOf("message/native-user/0"), saved)
        expansion.toggle()
        assertTrue(saved.isEmpty())
    }

    @Test
    fun taskResultOverridesActivityAndKeepsExistingStatusIconsAndColors() {
        val state = TranscriptDisclosureState(AnnotatedString("Task"), false, true, true, null, "")
        val waiting = state.copy(result = 2)
        assertFalse(waiting.working)
        assertEquals("wartet", waiting.statusDescription)
        assertEquals(R.drawable.ic_clock, AndroidTranscriptPlatform.drawable(waiting.icon))
        assertEquals(FactoryStyle.AMBER, waiting.iconColor)
        val success = state.copy(result = 1)
        assertFalse(success.working)
        assertEquals("abgeschlossen", success.statusDescription)
        assertEquals(R.drawable.ic_check_circle, AndroidTranscriptPlatform.drawable(success.icon))
        assertEquals(FactoryStyle.GREEN, success.iconColor)
        val failure = state.copy(result = -1)
        assertFalse(failure.working)
        assertEquals("fehlgeschlagen", failure.statusDescription)
        assertEquals(R.drawable.ic_x, AndroidTranscriptPlatform.drawable(failure.icon))
        assertEquals(FactoryStyle.RED, failure.iconColor)
        assertTrue(state.copy(active = false, result = 0).working)
    }

    @Test
    fun factoryPromptRemainsPetrolAndExpansionHasAnAccessibleTextLabel() {
        val prompt =
            TranscriptDisclosureState(
                AnnotatedString("Factory Prompt"),
                false,
                true,
                false,
                null,
                "",
            )
        assertEquals(FactoryStyle.PETROL, prompt.color)
        assertEquals(FactoryStyle.PETROL, prompt.iconColor)
        assertEquals(R.drawable.ic_plus, AndroidTranscriptPlatform.drawable(prompt.icon))
        assertEquals("Factory Prompt · ausklappen", prompt.description())
        val open = prompt.copy(open = true)
        assertEquals(R.drawable.ic_minus, AndroidTranscriptPlatform.drawable(open.icon))
        assertEquals("Factory Prompt · einklappen", open.description())
        assertEquals(
            FactoryStyle.PETROL,
            prompt.copy(caption = AnnotatedString("Vollständiger Factory-Auftrag")).color,
        )
        assertEquals(
            FactoryStyle.MUTED,
            prompt.copy(factory = false, caption = AnnotatedString("Native commands")).color,
        )
    }
}
