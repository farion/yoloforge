package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class TranscriptReviewDecisionTest {
    @Test
    fun stopAndSnapshotRequestAreDistinctFromPublicationApproval() {
        val stop =
            requireNotNull(
                TranscriptReviewDecision.fromFields(
                    mapOf("action" to "approve_stop", "no_change_reason" to "hör hier auf")
                )
            )
        assertEquals(R.string.open_code_review_stop_approved, stop.status)
        assertEquals("hör hier auf", stop.reason)
        assertNull(TranscriptReviewDecision.fromFields(mapOf("action" to "approve_stop")))
        val snapshot =
            requireNotNull(
                TranscriptReviewDecision.fromFields(mapOf("action" to "request_snapshot"))
            )
        assertEquals(R.string.open_code_review_snapshot_requested, snapshot.status)
        assertEquals(FactoryStyle.BLUE, snapshot.color)
    }

    @Test
    fun approvalRetainsOptionalNullableReasonAndOriginalWhitespace() {
        for (fields in
            listOf(
                mapOf("action" to "approve"),
                mapOf("action" to "approve", "no_change_reason" to null),
                mapOf("action" to "approve", "no_change_reason" to "  Original reason\n"),
            )) {
            val decision = requireNotNull(TranscriptReviewDecision.fromFields(fields))
            assertEquals(R.string.phase_approved, decision.status)
            assertEquals(FactoryStyle.GREEN, decision.color)
            assertEquals(fields["no_change_reason"], decision.reason)
        }
    }

    @Test
    fun decisionApprovalRequiresExactlyItsTwoFieldsAndANonNullReason() {
        assertNull(TranscriptReviewDecision.fromFields(mapOf("action" to "approve_decision")))
        assertNull(
            TranscriptReviewDecision.fromFields(
                mapOf("action" to "approve_decision", "no_change_reason" to null)
            )
        )
        for (reason in listOf("", " ", "\u2003", "Original reason")) {
            val decision =
                requireNotNull(
                    TranscriptReviewDecision.fromFields(
                        mapOf("action" to "approve_decision", "no_change_reason" to reason)
                    )
                )
            assertEquals(R.string.open_code_review_decision_approved, decision.status)
            assertEquals(reason, decision.reason)
        }
    }

    @Test
    fun reworkRequiresFollowupButKeepsOptionalProblemAndEvidenceWithoutRewritingThem() {
        assertNull(TranscriptReviewDecision.fromFields(mapOf("action" to "rework")))
        assertNull(
            TranscriptReviewDecision.fromFields(mapOf("action" to "rework", "followup" to null))
        )
        val decision =
            requireNotNull(
                TranscriptReviewDecision.fromFields(
                    mapOf(
                        "action" to "rework",
                        "problem" to "  Original problem\n",
                        "evidence" to null,
                        "followup" to "",
                    )
                )
            )
        assertEquals(R.string.open_code_review_rework, decision.status)
        assertEquals(FactoryStyle.AMBER, decision.color)
        assertEquals("  Original problem\n", decision.problem)
        assertNull(decision.evidence)
        assertEquals("", decision.followup)
    }

    @Test
    fun unknownFieldsCannotDisappearBehindRecognizedReviewTitles() {
        for (action in listOf("approve", "approve_decision", "rework")) {
            val fields =
                when (action) {
                    "approve_decision" -> mapOf("action" to action, "no_change_reason" to "reason")
                    "rework" -> mapOf("action" to action, "followup" to "followup")
                    else -> mapOf("action" to action)
                }
            assertNotNull(TranscriptReviewDecision.fromFields(fields))
            assertNull(TranscriptReviewDecision.fromFields(fields + ("future" to "Preserve me")))
            assertNull(TranscriptReviewDecision.fromFields(fields + ("future" to null)))
        }
    }

    @Test
    fun unknownMissingOrNullActionsAreNotReviewDecisions() {
        for (fields in listOf(emptyMap(), mapOf("action" to null), mapOf("action" to "future"))) {
            assertNull(TranscriptReviewDecision.fromFields(fields))
        }
    }

    @Test
    fun schemaProjectionDoesNotConsumeOrChangeItsInputFields() {
        val fields =
            linkedMapOf(
                "action" to "rework",
                "problem" to "problem",
                "evidence" to "evidence",
                "followup" to "followup",
            )
        val original = fields.toMap()
        TranscriptReviewDecision.fromFields(fields)
        assertEquals(original, fields)
        assertEquals(original.keys.toList(), fields.keys.toList())
    }
}
