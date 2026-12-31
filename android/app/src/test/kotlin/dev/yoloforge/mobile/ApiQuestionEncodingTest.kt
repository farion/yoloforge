package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ApiQuestionEncodingTest {
    @Test
    fun yolo720OptionSurvivesActualAndroidHttpAndOutboxAsUtf8() {
        val fixtureText = SharedFixtures.read("question-answer-utf8.json")
        val contextPath = "/v1/desktop/intents/710d7aed-8103-43d8-bbd9-8997771714ae/context"
        val answerPath = "/v1/questions/abbd26ad-601f-41ab-b953-f12eef8e097b/answer"
        for (contentType in
            arrayOf<String>("application/json", "application/json; charset=utf-8")) {
            val fixture = JSONObject(fixtureText)
            val original = fixture.toString()
            ArchiveHttpFixture().use { http ->
                http.reply(contextPath, json = fixtureText, contentType = contentType)
                http.reply(answerPath, json = """{"ok":true}""")
                val api = http.client
                val received = api.request("GET", contextPath, null)
                val question = received.getJSONObject("question")
                val selection =
                    question
                        .getJSONObject("external")
                        .getJSONObject("payload")
                        .getJSONArray("fields")
                        .getJSONObject(0)
                        .getJSONArray("options")
                        .getJSONObject(0)
                        .getString("value")
                assertEquals("Standardlizenz bestätigen", selection)
                assertEquals(
                    "Standardlizenz bestÃ¤tigen",
                    question.getJSONObject("answer").getString("q0"),
                )
                val path = "/v1/questions/" + question.getString("id") + "/answer"
                val body =
                    JSONObject()
                        .put("request_id", "69768990-60e4-493f-9738-8ccd327b8433")
                        .put("answer", JSONObject().put("q0", selection))
                api.requestJson(
                    "POST",
                    path,
                    Outbox.requestBody("POST", path, Outbox.wireBody(path, body)),
                )
                val sent = http.requests(answerPath).single()
                assertEquals("POST", sent.method)
                assertEquals("HTTP/1.1", sent.protocol)
                val wire = JSONObject(sent.body)
                assertEquals(selection, wire.getJSONObject("answer").getString("q0"))
                assertEquals(original, fixture.toString())
                assertEquals(
                    "Standardlizenz bestÃ¤tigen",
                    question.getJSONObject("answer").getString("q0"),
                )
            }
        }
    }
}
