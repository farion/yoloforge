package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals

class ProjectAutomationScriptsTest {
    @Test
    fun onlyStartedScriptExecutionsProjectAndTheirOriginalCommandIsRetained() {
        val script = "\n  ; /bin/bash -x '.factory/validate.sh' && echo done"
        assertEquals("", ProjectAutomationScripts.command(script, "pending", started = false))
        assertEquals(script, ProjectAutomationScripts.command(script, "pending", started = true))
        assertEquals(script, ProjectAutomationScripts.command(script, "running", started = false))
        assertEquals(
            "",
            ProjectAutomationScripts.command(
                "cat '.factory/validate.sh'",
                "completed",
                started = true,
            ),
        )
    }
}
