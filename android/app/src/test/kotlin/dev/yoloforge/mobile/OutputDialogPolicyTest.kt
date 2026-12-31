package dev.yoloforge.mobile

import org.json.JSONException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OutputDialogPolicyTest {
    @Test
    fun markdownFilePreviewUsesRichBlocksAndDocumentRelativeLinks() {
        val content =
            "# Vergleich\n\n**Startwert**\n\n| Ansicht | Bild |\n|---|---|\n| Sonne | [A](detail.jpg) |"
        val result = FilePreviewResult(content, 0)
        val target = "assets/d/README.MD#section"
        val blocks = requireNotNull(result.markdown(target))
        assertTrue(blocks.any { it is RichTranscriptBlock.TableRow })
        val visible = TranscriptRichTextProjection.textBlocks(blocks).joinToString()
        assertTrue(visible.contains("Vergleich") && visible.contains("Sonne"))
        assertFalse(visible.contains("**") || visible.contains("detail.jpg"))
        assertNull(result.markdown("note.txt"))
        assertEquals("assets/d/A+B.jpg", previewLink(target, "A+B.jpg"))
        assertEquals("docs/test.md#abc", previewLink(target, "../../docs/test.md#abc"))
        assertNull(previewLink(target, "../../../outside"))
    }

    @Test
    fun activityWidthCapsOnlyWideScreens() {
        assertEquals(-1, ActivityContainerBounds.surfaceWidth(360, 1920))
        assertEquals(-1, ActivityContainerBounds.surfaceWidth(960, 1920))
        assertEquals(1920, ActivityContainerBounds.surfaceWidth(961, 1920))
    }

    @Test
    fun windowBoundsUseViewportInsetsAndNeverBecomeNonpositive() {
        assertEquals(OutputDialogBounds(1068, 768), OutputDialogBounds.fit(1100, 800, 32, 1100))
        assertEquals(OutputDialogBounds(1100, 768), OutputDialogBounds.fit(2000, 800, 32, 1100))
        assertEquals(
            OutputDialogBounds(1968, 768),
            OutputDialogBounds.fit(2000, 800, 32, Int.MAX_VALUE),
        )
        assertEquals(OutputDialogBounds(1, 1), OutputDialogBounds.fit(0, 0, 32, 1100))
    }

    @Test
    fun scrollFollowsOnlyWhenRequestedOtherwiseKeepsTheExactPixelOffset() {
        assertEquals(87, OutputScrollRestore(87, false).target(2000))
        assertEquals(2000, OutputScrollRestore(87, true).target(2000))
    }

    @Test
    fun validationReadsAreOnlineThrottledAndNeverOverlap() {
        val gate = ValidationRefreshGate(100)
        assertFalse(gate.claim(true, 3099))
        assertFalse(gate.claim(false, 3100))
        assertTrue(gate.claim(true, 3100))
        assertFalse(gate.claim(true, 10_000))
        gate.complete()
        assertFalse(gate.claim(true, 6099))
        assertTrue(gate.claim(true, 6100))
    }

    @Test
    fun deletionRequiresAnExactNonemptyProjectName() {
        val check = ProjectDeletionConfirmation("Ä Projekt")
        assertFalse(check.matches(""))
        assertFalse(check.matches("ä Projekt"))
        assertFalse(check.matches("Ä Projekt "))
        assertTrue(check.matches("Ä Projekt"))
        assertFalse(ProjectDeletionConfirmation("").matches(""))
    }

    @Test
    fun completionRejectsRepeatedAndDismissedActions() {
        val completed = PickerCompletion()
        assertTrue(completed.claim())
        assertFalse(completed.open())
        assertFalse(completed.claim())
        val dismissed = PickerCompletion()
        dismissed.close()
        assertFalse(dismissed.claim())
    }

    @Test
    fun previewKeepsTextVerbatimAndProjectsEveryServerStatus() {
        val text = " \r\nline\tä\u0000"
        assertEquals(
            FilePreviewResult(text, 0),
            FilePreviewResult.project(JSONObject().put("status", "text").put("content", text)),
        )
        assertEquals(
            R.string.open_code_file_empty,
            FilePreviewResult.project(JSONObject().put("status", "text").put("content", "")).label,
        )
        val statuses =
            mapOf(
                "runner_unavailable" to R.string.open_code_file_runner_unavailable,
                "workspace_unavailable" to R.string.open_code_file_workspace_unavailable,
                "file_unavailable" to R.string.open_code_file_unavailable,
                "too_large" to 0,
                "not_text" to 0,
                "file" to 0,
                "image" to 0,
            )
        statuses.forEach { (status, label) ->
            assertEquals(
                FilePreviewResult(null, label),
                FilePreviewResult.project(JSONObject().put("status", status)),
            )
        }
    }

    @Test
    fun invalidPreviewRepliesFailInsteadOfInventingContent() {
        for (reply in
            listOf(
                JSONObject(),
                JSONObject().put("status", "new-status"),
                JSONObject().put("status", "text"),
            )) {
            assertThrows(JSONException::class.java) { FilePreviewResult.project(reply) }
        }
    }

    private fun release(status: String) =
        JSONObject()
            .put("status", status)
            .put("runner", "runner-id")
            .put("started_unix_ms", 123)
            .put("script", "v7")
            .put("checkout_commit", "abc")
            .put("checkout_dirty", true)
            .put("attributes", JSONObject().put("channel", "beta"))

    @Test
    fun releaseProjectionPreservesMetadataAndDisablesCancellationOfflineOrAfterRequest() {
        val run = release("running")
        val data = JSONObject().put("release", run).put("log", "raw\r\n output")
        val original = data.toString()
        fun project(online: Boolean) =
            ReleaseLogProjection.project(
                data,
                null,
                online,
                false,
                false,
                { "Runner name" },
                { "date:$it" },
            )
        val state = project(true)
        assertTrue(state.running)
        assertTrue(state.cancel)
        assertEquals("raw\r\n output", state.log)
        assertTrue(
            state.details.containsAll(
                listOf(
                    "date:123",
                    "Runner: Runner name",
                    "Ausgangscommit: abc",
                    "channel: beta",
                    "Der Checkout enthielt lokale Änderungen.",
                )
            )
        )
        assertEquals("Skriptversion: v7", state.script)
        assertFalse(project(false).cancel)
        assertEquals(original, data.toString())
        run.put("cancel_requested", true)
        assertFalse(project(true).cancel)
    }

    @Test
    fun releaseConnectionLossAndOfflineCachedLogsRemainVisible() {
        val data =
            JSONObject().put("release", release("failed")).put("log", "Runner connection lost.")
        val state = ReleaseLogProjection.project(data, null, false, true, false, { it }, { "$it" })
        assertTrue(state.connectionLost)
        assertTrue(state.offline)
        assertFalse(state.failed)
        assertEquals("Runner connection lost.", state.log)
        val loading =
            ReleaseLogProjection.project(
                null,
                release("running"),
                true,
                false,
                true,
                { it },
                { "$it" },
            )
        assertTrue(loading.loading)
        assertNull(loading.log)
        assertTrue(loading.running)
    }
}
