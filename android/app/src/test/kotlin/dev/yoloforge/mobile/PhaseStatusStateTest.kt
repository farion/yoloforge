package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class PhaseStatusStateTest {
    @Test
    fun showHidePreservesPresentationWithoutNativeWidgetState() {
        val state = PhaseStatusState()
        assertFalse(state.value.visible)
        state.show("Arbeitet", FactoryStyle.BLUE)
        assertEquals(
            PhasePill("Arbeitet", FactoryStyle.BLUE, R.drawable.ic_gear_six, true),
            state.value,
        )
        state.hide()
        assertEquals("Arbeitet", state.value.text)
        assertFalse(state.value.visible)
    }

    @Test
    fun acceptanceUsesTheCheckIconAndExplicitPhaseIconsRemainAuthoritative() {
        val state = PhaseStatusState()
        state.show(IntentState.WaitingAcceptance.de, FactoryStyle.PURPLE)
        assertEquals(R.drawable.ic_check_circle, state.value.icon)
        state.show("Phase", FactoryStyle.BLUE, R.drawable.ic_clock)
        assertEquals(R.drawable.ic_clock, state.value.icon)
    }
}
