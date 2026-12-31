package dev.yoloforge.mobile

import org.json.JSONException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.function.ThrowingRunnable

class ConversationQuestionsTest {
    @Test
    fun legacyFormInFullReceiptDoesNotTriggerDetailsRequest() {
        DelayedFactory().use { factory ->
            val row =
                JSONObject(
                    """
                    {"id":"legacy","command_id":"run","revision":1,"state":"answered",
                     "external":{"kind":"form","payload":{"questions":[
                       {"question":"Choose?","options":[{"label":"Yes","description":"Details"}]}]}},
                     "answer":[["Yes"]]}
                    """
                        .trimIndent()
                )
            val rows =
                ConversationQuestions()
                    .read(
                        Api(factory.endpoint(), "test-key"),
                        listOf(row),
                        setOf("run"),
                        null,
                        false,
                    )

            assertEquals(listOf(row), rows)
            assertEquals(0, factory.count(DETAILS))
        }
    }

    @Test
    fun cachedFormWithoutHeaderStaysInItsSessionAndRefreshesDelivery() {
        DelayedFactory().use { factory ->
            val client = Api(factory.endpoint(), "test-key")
            val questions = ConversationQuestions()
            val sources = mutableSetOf<String>("run")
            factory.reply(
                ConversationQuestionsTest.DETAILS,
                200,
                ConversationQuestionsTest.detail("chosen", "run", 1, "pending"),
            )

            val open = questions.read(client, mutableListOf<JSONObject>(), sources, "chosen", true)
            assertEquals(1, open.size.toLong())
            assertTrue(OpenCodeQuestion.isOpen(open.get(0)))
            assertEquals("chosen", open.get(0).getString("id"))
            assertEquals(
                "Antwort eingeben",
                open
                    .get(0)
                    .getJSONObject("external")
                    .getJSONObject("payload")
                    .getJSONArray("fields")
                    .getJSONObject(0)
                    .getString("title"),
            )
            assertEquals(1, factory.count(ConversationQuestionsTest.DETAILS).toLong())
            val cached = questions.read(client, mutableListOf<JSONObject>(), sources, null, false)
            assertEquals(1, cached.size.toLong())
            assertEquals("chosen", cached.get(0).getString("id"))
            assertTrue(OpenCodeQuestion.isOpen(cached.get(0)))
            assertTrue(
                questions
                    .read(
                        client,
                        mutableListOf<JSONObject>(),
                        mutableSetOf<String>("foreign-run"),
                        null,
                        true,
                    )
                    .isEmpty()
            )
            assertEquals(1, factory.count(ConversationQuestionsTest.DETAILS).toLong())

            factory.reply(
                ConversationQuestionsTest.DETAILS,
                200,
                ConversationQuestionsTest.detail("chosen", "run", 2, "answer_queued"),
            )
            assertEquals(
                "answer_queued",
                questions
                    .read(client, mutableListOf<JSONObject>(), sources, null, true)
                    .get(0)
                    .getString("state"),
            )
            factory.reply(
                ConversationQuestionsTest.DETAILS,
                200,
                ConversationQuestionsTest.detail("chosen", "run", 3, "answered"),
            )
            val answered =
                questions.read(client, mutableListOf<JSONObject>(), sources, null, true).get(0)
            assertEquals("answered", answered.getString("state"))
            assertEquals(3L, answered.getLong("revision"))
            assertEquals(3, factory.count(ConversationQuestionsTest.DETAILS).toLong())
        }
    }

    @Test
    fun missingHeaderDoesNotAllowUnrequestedQuestionDetails() {
        DelayedFactory().use { factory ->
            val client = Api(factory.endpoint(), "test-key")
            val questions = ConversationQuestions()
            factory.reply(
                ConversationQuestionsTest.DETAILS,
                200,
                ConversationQuestionsTest.detail("other", "run", 1, "pending"),
            )

            assertThrows<JSONException>(
                JSONException::class.java,
                ThrowingRunnable {
                    questions.read(
                        client,
                        mutableListOf<JSONObject>(),
                        mutableSetOf<String>("run"),
                        "chosen",
                        true,
                    )
                },
            )
        }
    }

    companion object {
        private const val DETAILS: String = "POST /v1/questions/details"

        private fun detail(id: String, run: String?, revision: Int, state: String?): String {
            return """
                   [{"id":"%s","command_id":"%s","revision":%d,"state":"%s",
                     "external":{"kind":"form","payload":{"fields":[{"title":"Antwort eingeben"}]}}}]
                   
                   """
                       .trimIndent()
                .format(id, run, revision, state)
        }
    }
}
