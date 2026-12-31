package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ProjectAutomationHistoryTest {
    @Test
    fun engineerKeepsOnlyProjectReleasesWhileMergerKeepsIntegrationHistoryToo() {
        val project = Row("handoffs", 10, release = "project")
        val integrated = Row("handoffs", 20, release = "integration", integration = 7)
        val unrelated = Row("handoffs", 25, identity = "unrelated")
        val projectRun = Row("history", 15, identity = "project")
        val integrationRun = Row("history", 21, identity = "integration")
        val unrelatedRun = Row("history", 26, identity = "unrelated")
        val rows = listOf(integrationRun, unrelated, projectRun, integrated, project, unrelatedRun)

        assertEquals(listOf(project, projectRun), ProjectAutomationHistory.engineer(rows))
        assertEquals(
            listOf(project, projectRun, integrated, integrationRun, unrelated),
            ProjectAutomationHistory.merger(rows),
        )
    }

    @Test
    fun validationOnlyHandsOffAnActualFailureWithRepairRequested() {
        assertTrue(ProjectAutomationHistory.validationHandsOff("failed", "repair_product"))
        assertTrue(ProjectAutomationHistory.validationHandsOff("script_error", "repair_scripts"))
        assertFalse(ProjectAutomationHistory.validationHandsOff("failed", "runner_reconnect"))
        assertFalse(ProjectAutomationHistory.validationHandsOff("succeeded", "repair_integration"))
    }

    private data class Row(
        override val kind: String,
        override val time: Long,
        override val identity: String = "",
        override val release: String? = null,
        override val integration: Long? = null,
        override val sequence: Long = 0,
    ) : AutomationHistoryRow
}
