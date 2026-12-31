package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test

class AutomationChronologyTest {
    @Test
    fun equalTimestampsKeepHandoffsAndFactoryStepsInServerSequence() {
        val view =
            JSONObject(
                """
                {
                  "git_operations": [
                    {"sequence": 8, "started_ms": 20},
                    {"sequence": 2, "started_ms": 20}
                  ],
                  "integration_events": [{"sequence": 4, "at_ms": 20}],
                  "handoffs": [{"sequence": 9, "at_ms": 20}],
                  "validations": [{
                    "integration": 5, "queued_ms": 20, "started_ms": 21, "finished_ms": 21,
                    "state": "failed", "next_action": "repair_integration"
                  }]
                }
                """
                    .trimIndent()
            )

        assertEquals(
            listOf(
                Triple("handoffs", 9L, 20L),
                Triple("git_operations", 2L, 20L),
                Triple("integration_events", 4L, 20L),
                Triple("validations", 5L, 20L),
                Triple("git_operations", 8L, 20L),
                Triple("validation_handoff", 5L, 21L),
            ),
            ProjectAutomation.timeline(view).map {
                Triple(
                    it.kind,
                    it.value.optLong("sequence", it.value.optLong("integration")),
                    it.time,
                )
            },
        )
    }

    @Test
    fun blankShellSegmentsDoNotDropTheFollowingScript() {
        val command = "\n  ; bash .factory/release.sh"
        val tool =
            JSONObject()
                .put("type", "tool")
                .put("tool", "bash")
                .put("state", JSONObject().put("status", "running").put("input", command))

        assertEquals(command, ProjectAutomation.scriptCommand(tool))
    }
}
