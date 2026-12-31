package dev.yoloforge.mobile

import kotlin.test.*

class RunnerWorkLineTest {
    @Test
    fun readAndDeliveryNoticesKeepTheirOwnCompleteTechnicalDetails() {
        val work =
            RunnerWork.project(
                listOf(
                    RunnerIssue("Result delivery 1", "offline", null),
                    RunnerIssue("Command 2", "OpenCode read transport unavailable", null),
                    RunnerIssue("Result delivery 3", "timeout", true),
                ),
                emptyList(),
            )
        val (read, pending) = work.entries
        assertEquals("Command 2: OpenCode read transport unavailable", read.details)
        assertEquals("Result delivery 1: offline\nResult delivery 3: timeout", pending.details)
        assertEquals(FactoryColors.AMBER, read.color)
        assertEquals(FactoryColors.AMBER, pending.color)
    }

    @Test
    fun failureWarningAndOrdinaryWorkKeepDistinctColorsAndLiteralText() {
        val (failure, warning, ordinary) =
            RunnerWork.project(
                    listOf(
                        RunnerIssue("Result delivery 1", "**literal**", false),
                        RunnerIssue("Upload", "timeout", true),
                    ),
                    listOf("Fehlerhaft · arbitrary\nwork  "),
                )
                .entries
        assertEquals(FactoryColors.RED, failure.color)
        assertEquals("Fehlerhaft · Result delivery 1: **literal**", failure.text)
        assertEquals(FactoryColors.AMBER, warning.color)
        assertEquals(FactoryColors.TEXT, ordinary.color)
        assertEquals("Fehlerhaft · arbitrary\nwork  ", ordinary.text)
        assertNull(ordinary.details)
        assertNull(failure.details)
    }
}
