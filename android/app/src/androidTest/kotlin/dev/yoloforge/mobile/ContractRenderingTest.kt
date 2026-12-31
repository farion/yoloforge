package dev.yoloforge.mobile

import android.view.View
import android.widget.LinearLayout
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ContractRenderingTest : ContractFixture() {
    @Test
    fun openCodeRendersArchivedMessagesAndCollapsesToolActivity() {
        val user = JSONObject("{\"type\":\"user\",\"text\":\"Zeige den Status\"}")
        val assistant =
            JSONObject(
                """
                {"type":"assistant","content":[
                  {"type":"tool","name":"read","state":{"input":{"path":"notes.md"},"content":[{"text":"Dateiinhalt"}]}},
                  {"type":"tool","tool":"list"},
                  {"type":"text","text":"**Ergebnis**"}]}
                
                """
                    .trimIndent()
            )
        val failure = arrayOf<Throwable?>(null)
        requireNotNull(getInstrumentation())
            .runOnMainSync({
                try {
                    val rows = LinearLayout(requireNotNull(getInstrumentation()).getTargetContext())
                    val renderer = OpenCodeTranscript(rows)
                    renderer.append(user)
                    renderer.append(assistant)
                    renderer.finish()
                    val prompt = rows.getChildAt(0) as TranscriptPromptView
                    assertEquals("\nZeige den Status\n", prompt.state().literal)
                    val group = rows.getChildAt(2) as TranscriptDisclosure
                    val details = group.getChildAt(1) as LinearLayout
                    assertEquals("2 Tools", group.state().caption.text)
                    assertEquals(View.GONE.toLong(), details.getVisibility().toLong())
                    group.toggle()
                    assertEquals(2, details.getChildCount().toLong())
                    val first = details.getChildAt(0)
                    assertTrue(
                        TranscriptPreviewCollector.lines(first).stream().anyMatch {
                            line: OpenCodeTranscript.PreviewLine? ->
                            "Dateiinhalt".contentEquals(requireNotNull(line).text)
                        }
                    )
                    assertEquals(
                        "<b>Ergebnis</b> &lt;img&gt;",
                        TranscriptMarkdown.html("**Ergebnis** <img>"),
                    )
                } catch (error: Throwable) {
                    failure[0] = error
                }
            })
        if (failure[0] != null) throw AssertionError(failure[0])
    }

    // Rich prose, prompt and compaction rendering contracts now run against
    // Compose semantics in TranscriptIntegrationComposeTest, not TextView internals.
    @Test
    fun encryptedReasoningRendersOnlyANonExpandableLabel() {
        val message =
            JSONObject(
                """
                {"type":"assistant","content":[{"type":"reasoning","text":"",
                  "native":{"itemId":"native-reasoning-item","reasoningEncryptedContent":"synthetic-ciphertext"}}]}
                
                """
                    .trimIndent()
            )
        val original = message.toString()
        val failure = arrayOf<Throwable?>(null)
        requireNotNull(getInstrumentation())
            .runOnMainSync({
                try {
                    val context = requireNotNull(getInstrumentation()).getTargetContext()
                    val rows = LinearLayout(context)
                    val renderer = OpenCodeTranscript(rows)
                    renderer.append(message)
                    renderer.finish()
                    assertEquals(1, rows.getChildCount().toLong())
                    val status = rows.getChildAt(0) as TranscriptPanelView
                    assertEquals(
                        context.getString(R.string.open_code_thinking),
                        status.textBlocks().get(0),
                    )
                    assertFalse(status.isClickable())
                    assertFalse(status.performClick())
                    assertEquals(1, rows.getChildCount().toLong())
                    assertEquals(original, message.toString())
                } catch (error: Throwable) {
                    failure[0] = error
                }
            })
        if (failure[0] != null) throw AssertionError(failure[0])
    }

    @Test
    fun encryptedReasoningDoesNotSplitActivityOrRemainBeforeAReply() {
        val tool =
            JSONObject(
                """
                {"type":"assistant","content":[{"type":"tool","name":"read"}]}
                
                """
                    .trimIndent()
            )
        val reasoning =
            JSONObject(
                """
                {"type":"assistant","content":[{"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic"}}]}
                
                """
                    .trimIndent()
            )
        val message =
            JSONObject(
                """
                {"type":"assistant","content":[
                  {"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic"}},
                  {"type":"tool","name":"grep"},
                  {"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic"}},
                  {"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic"}}]}
                
                """
                    .trimIndent()
            )
        val replyMessage =
            JSONObject(
                """
                {"type":"assistant","content":[{"type":"text","text":"Antwort im Verlauf"}]}
                
                """
                    .trimIndent()
            )
        val failure = arrayOf<Throwable?>(null)
        requireNotNull(getInstrumentation())
            .runOnMainSync({
                try {
                    val rows = LinearLayout(requireNotNull(getInstrumentation()).getTargetContext())
                    rows.setOrientation(LinearLayout.VERTICAL)
                    for (answered in booleanArrayOf(false, true)) {
                        rows.removeAllViews()
                        val renderer = OpenCodeTranscript(rows)
                        renderer.append(tool)
                        renderer.append(reasoning)
                        renderer.append(message)
                        if (answered) renderer.append(replyMessage)
                        renderer.finish()
                        assertEquals(3, rows.getChildCount().toLong())
                        val group = rows.getChildAt(0) as TranscriptDisclosure
                        assertTrue(group.state().caption.text.contains("2"))
                        if (!answered) {
                            val status = rows.getChildAt(2) as TranscriptPanelView
                            assertEquals(
                                rows.getContext().getString(R.string.open_code_thinking),
                                status.textBlocks().get(0),
                            )
                        }
                    }
                    val group = rows.getChildAt(0) as LinearLayout
                    val toggle = group.getChildAt(0) as TranscriptDisclosureView
                    val reply = rows.getChildAt(2) as LinearLayout
                    val marker = group.getLeft() + toggle.getLeft() + toggle.getPaddingLeft()
                    assertTrue(marker > 0)
                    assertEquals(
                        "Antwort im Verlauf",
                        TranscriptPreviewCollector.lines(reply).get(0).text.toString(),
                    )
                    assertEquals(
                        marker.toLong(),
                        (reply.getLeft() + reply.getPaddingLeft()).toLong(),
                    )
                } catch (error: Throwable) {
                    failure[0] = error
                }
            })
        if (failure[0] != null) throw AssertionError(failure[0])
    }

    @Test
    fun intentDetailsPreserveOriginalPromptAndFormatModel() {
        val intent =
            JSONObject()
                .put("title", "Kurztitel")
                .put("description", "Alter Prompt")
                .put("prompt", "Erste Zeile\n\n  Zweite Zeile")
        assertEquals("Erste Zeile\n\n  Zweite Zeile", IntentText.prompt(intent))
        intent.put("prompt", JSONObject.NULL)
        assertEquals("Alter Prompt", IntentText.prompt(intent))
        assertEquals(
            "Model / Provider",
            ModelLabels.label(
                JSONObject().put("model_id", "Model").put("provider_id", "Provider"),
                "provider_id",
                null,
            ),
        )
    }

    @Test
    fun conditionalMultiChoiceFormPreservesTypesAndDrafts() {
        val failure = arrayOf<Throwable?>(null)
        requireNotNull(getInstrumentation())
            .runOnMainSync({
                try {
                    val context = requireNotNull(getInstrumentation()).getTargetContext()
                    val page = LinearLayout(context)
                    val schema =
                        JSONArray(
                            "[{\"key\":\"count\",\"type\":\"integer\",\"default\":3},{\"key\":\"features\",\"type\":\"multiselect\",\"minItems\":1,\"options\":[{\"value\":\"mouse\",\"label\":\"Maussteuerung\"}],\"default\":[\"mouse\"]},{\"key\":\"hidden\",\"type\":\"string\",\"required\":true,\"when\":[{\"key\":\"count\",\"op\":\"eq\",\"value\":9}]},{\"key\":\"visible\",\"type\":\"string\",\"default\":\"retained\",\"when\":[{\"key\":\"count\",\"op\":\"eq\",\"value\":3}]}]"
                        )
                    val editor = FormEditor(context, page, schema, null)
                    val answer = editor.answer()
                    assertTrue("Integer must not become a JSON double", answer.get("count") is Long)
                    assertEquals("mouse", answer.getJSONArray("features").getString(0))
                    assertFalse(answer.has("hidden"))
                    assertEquals("retained", answer.getString("visible"))
                    val draft = editor.draft()
                    val restored = FormEditor(context, LinearLayout(context), schema, draft)
                    assertEquals(answer.toString(), restored.answer().toString())
                    draft.put("count", "9")
                    val changed = FormEditor(context, LinearLayout(context), schema, draft)
                    try {
                        changed.answer()
                        fail("Conditional required field ignored")
                    } catch (expected: Exception) {}
                } catch (e: Throwable) {
                    failure[0] = e
                }
            })
        if (failure[0] != null) throw AssertionError(failure[0])
    }

    @Test
    fun archiveBinaryIntegrityAndInlineExtraction() {
        val inline =
            JSONObject(
                "{\"mime\":\"application/octet-stream\",\"name\":\"../../proof.bin\",\"uri\":\"data:application/octet-stream;base64,AP9QREY=\"}"
            )
        val message =
            JSONObject().put("id", "msg_test").put("text", "Ungekuerzter Text").put("file", inline)
        val files = ArchiveContent.files(message)
        assertEquals(1, files.size.toLong())
        assertArrayEquals(
            byteArrayOf(0, 255.toByte(), 80, 68, 70),
            ArchiveContent.bytes(files.get(0)),
        )
        assertTrue(ArchiveContent.render(message).contains("Ungekuerzter Text"))
        assertFalse(ArchiveContent.render(message).contains("AP9QREY="))
        assertFalse(ArchiveContent.safeName("../../proof.bin").contains("/"))
        files.get(0).put("sha256", "0".repeat(64))
        try {
            ArchiveContent.bytes(files.get(0))
            fail("Corrupt attachment exported")
        } catch (expected: Exception) {}
        val nested = JSONObject().put(ArchiveContent.KEY, JSONArray().put(files.get(0)))
        assertEquals(
            "Snapshot metadata must not be decoded twice",
            1,
            ArchiveContent.files(nested).size.toLong(),
        )
    }
}
