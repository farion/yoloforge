package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReasoningOptionsTest {
    @Test
    fun nativeFastAndBaseRemainDistinctWithTheirOwnVariants() {
        val options =
            ArchiveHttpFixture().use { http ->
                http.reply("/v1/model-settings/setup", json = """{"managed":true}""")
                http.reply(
                    "/v1/model-settings",
                    json =
                        """{"accesses":[{"id":"openai-test","name":"OpenAI","models":["base","base-fast"],
            "details":{"base":{"name":"Base","variants":["low","high"]},"base-fast":{"name":"Base Fast","variants":["low"]}}}],
            "default_model":{"access_id":"openai-test","model_id":"base"},"reasoning":{"default":{"mode":"variant","id":"low"}}}""",
                )
                http.reply(
                    "/v1/projects/project/models",
                    json =
                        """{"roles":{"implementer":{"access_id":"openai-test","model_id":"base-fast"}}}""",
                )
                DirectOptions.load(http.client, "project").also {
                    assertEquals(1, http.count("/v1/model-settings"))
                }
            }
        assertEquals("Base Fast / OpenAI", options.models[2].label)
        assertEquals(
            "base-fast / low / OpenAI",
            SessionModels.initialDetails(options, 0, ReasoningOptions.inherit(), "Default"),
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
        val factory =
            FactoryModelSettings.decode(
                """{"accesses":[],"reasoning":{"default":{"mode":"variant","id":"high"}}}"""
            )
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
        assertEquals(
            "gpt-6.1-sol-fast / low / OpenAI",
            ModelLabels.execution(model, "access_id", "OpenAI", "low"),
        )
    }
}
