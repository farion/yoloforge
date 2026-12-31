package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OpenCodeQuestionTest {
    @Test
    fun unsupportedQuestionReceiptRemainsInHistoryWithEveryOriginalValue() {
        val row =
            JSONObject(
                """
                {"id":"future","command_id":"run","state":"rejected","observed_unix_ms":2,
                 "answer":{"q0":{"choice":["*",null,7]}},"orchestration_note":"Original *note*",
                 "external":{"kind":"form","external_id":"frm_future","payload":{
                   "title":"Questions","metadata":{"kind":"question","future":[true,{"a":"<tag>"}]},
                   "fields":[{"key":"q0","type":"matrix","shape":[2,3]}]}}}
                """
                    .trimIndent()
            )
        val message =
            ConversationHistory.Message(
                "run",
                JSONObject("""{"id":"next","time":{"created":3}}"""),
                1,
                1,
            )
        val history =
            IntentHistoryProjection.merge(
                listOf(message),
                emptyList(),
                listOf(row).map(OpenCodeQuestion::forHistory),
            )

        assertEquals(2, history.size)
        val question = requireNotNull(history.first().question)
        assertEquals("future", question.id())
        assertEquals(row.toString(2), question.plaintext())
        assertNull(OpenCodeQuestion.from(row))
        assertFalse(OpenCodeQuestion.allowsInlineAnswer(row))
    }

    @Test
    fun completeLegacyQuestionsAreNotMetadataAndStayReadOnlyAtTheirNativeCall() {
        val row =
            JSONObject(
                """
                {"id":"legacy","command_id":"run","state":"pending",
                 "external":{"kind":"form","payload":{"questions":[
                   {"header":"Scope","question":"Which scope?","options":[
                     {"label":"All","description":"**Every** record."}],"custom":false}],
                   "future":"keep this too"}}}
                """
                    .trimIndent()
            )
        val tool =
            JSONObject(
                """{"tool":"question","state":{"input":{"questions":[{"question":"Which scope?"}]}}}"""
            )
        val source =
            ConversationHistory.Message(
                "run",
                JSONObject().put("parts", JSONArray().put(tool)),
                1,
                1,
            )
        val later = ConversationHistory.Message("run", JSONObject().put("id", "later"), 2, 2)

        assertFalse(ConversationQuestions.metadata(row))
        assertNull(OpenCodeQuestion.from(row))
        assertFalse(OpenCodeQuestion.allowsInlineAnswer(row))
        val question = OpenCodeQuestion.forHistory(row)
        assertEquals(row.toString(2), question.plaintext())
        assertEquals(
            OpenCodeQuestion.Placement(0, false),
            question.placement(listOf(source, later)),
        )
        assertFalse(question.matchesPart(tool))

        val payload = row.getJSONObject("external").getJSONObject("payload")
        payload.put("questions", JSONArray("""[{"header":"Scope","question":"Which scope?"}]"""))
        assertFalse(ConversationQuestions.metadata(row))
        payload.put("_factory_metadata_only", true)
        assertTrue(ConversationQuestions.metadata(row))
    }

    @Test
    fun invalidFieldEntriesDoNotTurnIntoAnAnswerableSubset() {
        val row =
            JSONObject(
                """
                {"state":"pending","external":{"kind":"form","payload":{
                  "title":"Questions","fields":[{"key":"q0","type":"string"},false]}}}
                """
                    .trimIndent()
            )

        assertNull(OpenCodeQuestion.from(row))
        assertFalse(OpenCodeQuestion.allowsInlineAnswer(row))
        assertEquals(row.toString(2), OpenCodeQuestion.forHistory(row).plaintext())
    }

    @Test
    fun unsupportedConstraintsAndMalformedOptionsDoNotBecomeEditableStrings() {
        for (extra in listOf(""""pattern":"[A-Z]+"""", """"options":[{"value":"OK"},false]""")) {
            val row =
                JSONObject(
                    """
                    {"state":"pending","external":{"kind":"form","payload":{"title":"Questions",
                      "fields":[{"key":"q0","type":"string",$extra}]}}}
                    """
                        .trimIndent()
                )

            assertNull(OpenCodeQuestion.from(row))
            assertFalse(OpenCodeQuestion.allowsInlineAnswer(row))
            assertEquals(row.toString(2), OpenCodeQuestion.forHistory(row).plaintext())
        }
    }

    @Test
    fun nativeComposerAndSupportedInlineActionsRemainAvailable() {
        val native = requireNotNull(question())
        assertNull(OpenCodeQuestion.forHistory(native.row).plaintext())
        assertFalse(OpenCodeQuestion.allowsInlineAnswer(native.row))
        assertTrue(
            OpenCodeQuestion.allowsInlineAnswer(
                JSONObject("""{"external":{"kind":"permission","payload":{"action":"read"}}}""")
            )
        )
        assertTrue(
            OpenCodeQuestion.allowsInlineAnswer(
                JSONObject(
                    """
                    {"external":{"kind":"form","payload":{"metadata":{"kind":"mcp-elicitation"},
                      "fields":[{"key":"count","type":"integer"}]}}}
                    """
                        .trimIndent()
                )
            )
        )
    }

    @Test
    fun mcpConsentDisplaysTheNativeMessageWithoutInventingOtherDescriptions() {
        val payload =
            JSONObject(
                """
                {"metadata":{"kind":"mcp-elicitation","message":"Collect prompts, code, screenshots and scene metadata?"}}
                
                """
                    .trimIndent()
            )
        assertEquals(
            "Collect prompts, code, screenshots and scene metadata?",
            OpenCodeQuestion.description(payload),
        )
        payload.put("description", "Original description")
        assertEquals("Original description", OpenCodeQuestion.description(payload))
        payload.put("description", " ")
        payload.getJSONObject("metadata").put("kind", "other")
        assertEquals("", OpenCodeQuestion.description(payload))
    }

    @Test
    fun answeredToolPreservesMultipleQuestionsOptionsAndCustomAnswers() {
        val part =
            JSONObject(
                """
                {"name":"question","state":{"input":{"questions":[
                  {"header":"Scope","question":"Which scope?","multiple":true,"custom":false,"options":[
                    {"label":"All","description":"Include everything."},{"label":"New","description":"Only new entries."}]},
                  {"question":"Anything else?","options":[]}
                ]},"metadata":{"answers":[["All","New"],["My own answer"]]}}}
                
                """
                    .trimIndent()
            )
        val prompts = OpenCodeQuestion.presentationPrompts(part)
        assertEquals(2, prompts.size.toLong())
        assertEquals("Scope", prompts.get(0).getString("header"))
        assertEquals(
            "Include everything.",
            prompts.get(0).getJSONArray("options").getJSONObject(0).getString("description"),
        )
        assertEquals(
            mutableListOf<MutableList<String>>(
                mutableListOf<String>("All", "New"),
                mutableListOf<String>("My own answer"),
            ),
            OpenCodeQuestion.presentationAnswers(part, 2),
        )
        assertNull(OpenCodeQuestion.presentationAnswers(part, 1))
        part.getJSONObject("state").getJSONObject("metadata").put("answers", JSONArray("[[],[]]"))
        assertEquals(
            mutableListOf<MutableList<Any>>(mutableListOf<Any>(), mutableListOf<Any>()),
            OpenCodeQuestion.presentationAnswers(part, 2),
        )
        prompts.get(0).put("future", "Keep native extensions visible")
        assertTrue(OpenCodeQuestion.presentationPrompts(part).isEmpty())
    }

    @Test
    fun missingAndMalformedAnswersNeverBecomeInventedSelections() {
        val part =
            JSONObject(
                """
                {"name":"question","state":{"input":{"questions":[{"question":"Choose","options":[{"label":"Yes"}]}]}}}
                
                """
                    .trimIndent()
            )
        assertEquals(1, OpenCodeQuestion.presentationPrompts(part).size.toLong())
        assertNull(OpenCodeQuestion.presentationAnswers(part, 1))
        part
            .getJSONObject("state")
            .put("metadata", JSONObject().put("answers", JSONArray("[[true]]")))
        assertNull(OpenCodeQuestion.presentationAnswers(part, 1))
        part
            .getJSONObject("state")
            .getJSONObject("input")
            .getJSONArray("questions")
            .getJSONObject(0)
            .getJSONArray("options")
            .getJSONObject(0)
            .put("future", true)
        assertTrue(OpenCodeQuestion.presentationPrompts(part).isEmpty())
    }

    @Test
    fun searchProviderConsentAnchorsBeforeItsSearchInsteadOfTheFinalAnswer() {
        val row =
            JSONObject(
                """
                {"id":"provider","command_id":"run","state":"answered","answer":{"choice":"allow"},
                 "external":{"kind":"form","external_id":"frm_provider","payload":{
                   "title":"Web Search","metadata":{"kind":"websearch.provider"},
                   "fields":[{"key":"choice","type":"string","description":"Allow web search?",
                     "options":[{"value":"allow","label":"Allow search"}]}]}}}
                
                """
                    .trimIndent()
            )
        val question = requireNotNull(OpenCodeQuestion.from(row))
        assertNotNull(question)
        assertTrue(question.beforeSource())
        for (collection in arrayOf<String>("content", "parts")) {
            val search =
                JSONObject()
                    .put("id", "msg_search")
                    .put("type", "assistant")
                    .put(
                        collection,
                        JSONArray(
                            """
                            [{"type":"tool","id":"call_search","name":"websearch",
                              "state":{"status":"completed","metadata":{"provider":"parallel"},
                                "input":{"query":"Claude auth"},"content":[{"type":"text","text":"Search result"}]}}]
                            
                            """
                                .trimIndent()
                        ),
                    )
            val rows =
                mutableListOf<ConversationHistory.Message>(
                    ConversationHistory.Message("run", JSONObject().put("id", "intro"), 1, 1),
                    ConversationHistory.Message("run", search, 2, 2),
                    ConversationHistory.Message("run", JSONObject().put("id", "final"), 3, 3),
                )
            assertEquals(OpenCodeQuestion.Placement(1, true), question.placement(rows))
            assertEquals("Allow search", question.answerText(row.getJSONObject("answer")))
            assertEquals(
                "Never anchor to another execution",
                -1,
                question
                    .placement(
                        mutableListOf<ConversationHistory.Message>(
                            ConversationHistory.Message("other", search, 1, 1)
                        )
                    )
                    .index
                    .toLong(),
            )
        }
    }

    @Test
    fun historicalQuestionPrecedesImplementationAcrossContinuationArchives() {
        val form =
            JSONObject(
                """
                {"id":"q","command_id":"initial","state":"answered","observed_unix_ms":99,
                 "external":{"kind":"form","external_id":"frm_ask","payload":{"title":"Questions","fields":[
                  {"key":"q0","type":"string","title":"Einsatzbereich","description":"Wo soll Claude verfügbar sein?"}]}}}
                
                """
                    .trimIndent()
            )
        val intro =
            ConversationHistory.Message(
                "continued",
                JSONObject(
                    """
                    {"id":"intro","time":{"created":10}}
                    
                    """
                        .trimIndent()
                ),
                1,
                1,
            )
        val ask =
            ConversationHistory.Message(
                "continued",
                JSONObject(
                    """
                    {"id":"ask","content":[{"type":"tool","id":"call_question","name":"functions.question",
                      "state":{"input":{"questions":[{"header":"Einsatzbereich","question":"Wo soll Claude verfügbar sein?"}]}}}]}
                    
                    """
                        .trimIndent()
                ),
                2,
                2,
            )
        val implementation =
            ConversationHistory.Message(
                "continued",
                JSONObject(
                    """
                    {"id":"implementation","time":{"created":30}}
                    
                    """
                        .trimIndent()
                ),
                3,
                3,
            )
        assertEquals(
            OpenCodeQuestion.Placement(1, false),
            requireNotNull(OpenCodeQuestion.from(form))
                .placement(mutableListOf<ConversationHistory.Message>(intro, ask, implementation)),
        )
        form.put("observed_unix_ms", 20)
        assertEquals(
            OpenCodeQuestion.Placement(1, true),
            requireNotNull(OpenCodeQuestion.from(form))
                .placement(mutableListOf<ConversationHistory.Message>(intro, implementation)),
        )
    }

    @Test
    fun archivePositionsOutrankMessageClocksAndRevisionOrder() {
        val ask =
            ConversationHistory.Message(
                "run",
                JSONObject(
                    """
                    {"id":"ask","time":{"created":30}}
                    
                    """
                        .trimIndent()
                ),
                9,
                1,
            )
        val reply =
            ConversationHistory.Message(
                "run",
                JSONObject(
                    """
                    {"id":"reply","time":{"created":10}}
                    
                    """
                        .trimIndent()
                ),
                2,
                2,
            )
        val oldAsk = ConversationHistory.Message("run", JSONObject().put("id", "ask"), 1, 1)
        val ordered =
            ConversationHistory.orderedWindow(
                mutableListOf<MutableList<ConversationHistory.Message>>(
                    mutableListOf<ConversationHistory.Message>(oldAsk, reply),
                    mutableListOf<ConversationHistory.Message>(ask),
                )
            )
        assertEquals(mutableListOf<ConversationHistory.Message>(ask, reply), ordered)
        assertEquals(
            mutableListOf<ConversationHistory.Message>(ask, reply),
            ConversationHistory.ordered(listOf(ordered)),
        )
    }

    @Test
    fun factoryHandoffFollowsFinalReplyAcrossArchiveOwners() {
        val handoff =
            requireNotNull(
                OpenCodeQuestion.from(
                    JSONObject(
                        """
                        {"id":"handoff","command_id":"initial","state":"answered",
                         "external":{"kind":"permission","external_id":"per_handoff","payload":{
                          "action":"factory_handoff","source":{"type":"tool","id":"call_handoff","messageID":"msg_handoff"}}}}
                        
                        """
                            .trimIndent()
                    )
                )
            )
        assertNotNull(handoff)
        val call =
            ConversationHistory.Message("continued", JSONObject().put("id", "msg_handoff"), 2, 2)
        val finalReply =
            ConversationHistory.Message("continued", JSONObject().put("id", "final"), 3, 3)
        assertEquals(
            OpenCodeQuestion.Placement(1, false),
            handoff.placement(mutableListOf<ConversationHistory.Message>(call, finalReply)),
        )
        val next = ConversationHistory.Message("next-agent", JSONObject().put("id", "review"), 4, 4)
        assertEquals(
            OpenCodeQuestion.Placement(1, false),
            handoff.placement(mutableListOf<ConversationHistory.Message>(call, finalReply, next)),
        )
        val followup =
            ConversationHistory.Message(
                "continued",
                JSONObject().put("id", "followup").put("type", "user"),
                4,
                4,
            )
        val working =
            ConversationHistory.Message(
                "continued",
                JSONObject().put("id", "working").put("type", "assistant"),
                5,
                5,
            )
        assertEquals(
            OpenCodeQuestion.Placement(1, false),
            handoff.placement(
                mutableListOf<ConversationHistory.Message>(call, finalReply, followup, working)
            ),
        )
        assertEquals(
            OpenCodeQuestion.Placement(-1, false),
            handoff.placement(mutableListOf<ConversationHistory.Message>(next)),
        )
        assertEquals(
            OpenCodeQuestion.Placement(-1, false),
            handoff.placement(mutableListOf<ConversationHistory.Message>()),
        )
        handoff.row.put("observed_unix_ms", 1)
        next.value.put("time", JSONObject().put("created", 99))
        assertEquals(
            OpenCodeQuestion.Placement(-1, false),
            handoff.placement(mutableListOf<ConversationHistory.Message>(next)),
        )
    }

    @Test
    fun successfulCommandIsNotAHandoffUntilItsReviewerIsQueued() {
        val command = JSONObject().put("id", "implementation").put("state", "succeeded")
        val unrelated =
            JSONObject()
                .put(
                    "agent_spec",
                    JSONObject().put("role", "reviewer").put("review_source", "other"),
                )
        val reviewer =
            JSONObject()
                .put(
                    "agent_spec",
                    JSONObject().put("role", "reviewer").put("review_source", "implementation"),
                )
        assertFalse(IntentFlow.factoryHandoffTransferred(command, mutableListOf<JSONObject>()))
        assertFalse(
            IntentFlow.factoryHandoffTransferred(command, mutableListOf<JSONObject>(unrelated))
        )
        assertTrue(
            IntentFlow.factoryHandoffTransferred(
                command,
                mutableListOf<JSONObject>(unrelated, reviewer),
            )
        )
        reviewer.getJSONObject("agent_spec").put("role", "implementer")
        assertFalse(
            IntentFlow.factoryHandoffTransferred(command, mutableListOf<JSONObject>(reviewer))
        )
        assertFalse(
            IntentFlow.factoryHandoffTransferred(null, mutableListOf<JSONObject>(unrelated))
        )
    }

    private fun question(): OpenCodeQuestion? {
        return OpenCodeQuestion.from(
            JSONObject(
                """
                {"id":"question","revision":1,"external":{"kind":"form","payload":{
                  "title":"Questions","fields":[
                    {"key":"q0","type":"string","required":true,"custom":true,
                     "options":[{"value":"yes","label":"Yes"}]},
                    {"key":"q1","type":"multiselect","required":true,"custom":true,"minItems":2,
                     "options":[{"value":"a","label":"First option"}]},
                    {"key":"q2","type":"string"}
                  ]}}}
                
                """
                    .trimIndent()
            )
        )
    }

    @Test
    fun reviewRequiresAllRequiredAnswersAndOmitsUntouchedOptionalFields() {
        val reply = OpenCodeQuestion.Reply(requireNotNull(question()), null)
        assertTrue(reply.multi())
        reply.index = reply.choices.size
        assertTrue(reply.review())
        assertFalse(reply.ready())
        reply.index = 0
        requireNotNull(reply.active()).select("yes")
        assertFalse(requireNotNull(reply.active()).editable())
        assertEquals("Yes", requireNotNull(reply.active()).editorText())
        reply.index = 1
        requireNotNull(reply.active()).select("a")
        assertFalse(reply.ready())
        requireNotNull(reply.active()).own = true
        requireNotNull(reply.active()).text = "Second option"
        reply.index = reply.choices.size
        assertTrue(reply.ready())
        val answer = reply.answer()
        assertEquals("yes", answer.getString("q0"))
        assertEquals("[\"a\",\"Second option\"]", answer.getJSONArray("q1").toString())
        assertFalse(answer.has("q2"))
    }

    @Test
    fun returningToOwnAnswerRestoresItsDraftWithoutOverwritingTheProvidedChoice() {
        val reply = OpenCodeQuestion.Reply(requireNotNull(question()), null)
        requireNotNull(reply.active()).own = true
        requireNotNull(reply.active()).text = "Own answer"
        requireNotNull(reply.active()).select("yes")
        reply.images.add(
            JSONObject()
                .put("name", "answer.png")
                .put("mime", "image/png")
                .put("data", "iVBORw0KGgo=")
        )
        val restored = OpenCodeQuestion.Reply(requireNotNull(question()), reply.draft())
        assertEquals("answer.png", restored.images.get(0).getString("name"))
        assertFalse(restored.answer().has("images"))
        assertFalse(requireNotNull(restored.active()).editable())
        assertEquals("Yes", requireNotNull(restored.active()).editorText())
        requireNotNull(restored.active()).own = true
        assertTrue(requireNotNull(restored.active()).editable())
        assertEquals("Own answer", requireNotNull(restored.active()).editorText())
    }
}
