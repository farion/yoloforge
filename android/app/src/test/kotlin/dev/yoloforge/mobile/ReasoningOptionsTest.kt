package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReasoningOptionsTest {
    @Test
    fun nativeFastAndBaseRemainDistinctWithTheirOwnVariants() {
        val options = DirectOptions()
        options.addModels(
            JSONObject(
                """{"id":"openai-test","name":"OpenAI","models":["base","base-fast"],
            "details":{"base":{"name":"Base","variants":["low","high"]},"base-fast":{"name":"Base Fast","variants":["low"]}}}"""
            )
        )
        assertEquals(3, options.models.size)
        assertEquals("base-fast", options.models[2].value!!.getString("model_id"))
        assertEquals(listOf("low"), options.variants(options.models[2].value))
        assertEquals(
            "model_default",
            ReasoningOptions.normalize(
                    ReasoningOptions.variant("high"),
                    options.variants(options.models[2].value),
                )
                .getString("mode"),
        )
        assertTrue(
            options
                .variants(JSONObject().put("access_id", "openai-test").put("model_id", "unknown"))
                .isEmpty()
        )
    }

    @Test
    fun explicitModelDefaultStopsIndependentReasoningInheritance() {
        val factory = JSONObject("""{"reasoning":{"default":{"mode":"variant","id":"high"}}}""")
        val project = JSONObject("""{"reasoning":{"implementer":{"mode":"variant","id":"low"}}}""")
        assertEquals(
            "low",
            ReasoningOptions.effective(ReasoningOptions.inherit(), project, factory).getString("id"),
        )
        assertEquals(
            "model_default",
            ReasoningOptions.effective(ReasoningOptions.modelDefault(), project, factory)
                .getString("mode"),
        )
        val model = JSONObject("""{"access_id":"openai-test","model_id":"gpt-6.1-sol-fast"}""")
        val accesses = JSONArray("""[{"id":"openai-test","name":"OpenAI","models":[]}]""")
        assertEquals(
            "gpt-6.1-sol-fast / low / OpenAI",
            ModelLabels.execution(model, "access_id", accesses, "low"),
        )
    }
}
