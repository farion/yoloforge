package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals

class RunnerActivityTest {
    @Test
    fun onlyAnswerablePhasesWaitAndFinalizingStillCountsAsActive() {
        val activity = RunnerActivity()
        assertEquals("Leerlauf", activity.text())
        activity.record("accepted", "waiting_input", false)
        activity.record("accepted", "finished", true)
        activity.record("succeeded", "running", false)
        assertEquals("Leerlauf", activity.text())
        activity.record("accepted", "finalizing", true)
        activity.record("accepted", "starting", true)
        activity.record("pending", "", true)
        assertEquals("1 aktiv · 1 wartet auf Antwort · 1 eingereiht", activity.text())
        activity.record("accepted", "waiting_input", true)
        assertEquals("1 aktiv · 2 warten auf Antwort · 1 eingereiht", activity.text())
    }
}
