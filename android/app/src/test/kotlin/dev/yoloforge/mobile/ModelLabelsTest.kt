package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ModelLabelsTest {
    private fun selection(key: String, provider: String?): JSONObject {
        return JSONObject().put(key, provider).put("model_id", "gpt-6.1-sol")
    }

    @Test
    fun resolvesProfilesAndSelectionsWithoutChangingTheirIds() {
        val accesses =
            JSONArray().put(JSONObject().put("id", "factory-openai-123").put("name", "OpenAI Sub"))
        for (key in arrayOf<String>("provider_id", "access_id")) {
            val model = selection(key, "factory-openai-123")
            assertEquals("gpt-6.1-sol / OpenAI Sub", ModelLabels.label(model, key, accesses))
            assertEquals("factory-openai-123", model.getString(key))
        }
        accesses.getJSONObject(0).put("name", "My subscription")
        assertEquals(
            "gpt-6.1-sol / My subscription",
            ModelLabels.label(selection("access_id", "factory-openai-123"), "access_id", accesses)
        )
    }

    @Test
    fun missingNamesAndLegacyProvidersRemainUsable() {
        assertEquals("", ModelLabels.label(null, "access_id", null))
        assertEquals(
            "gpt-6.1-sol",
            ModelLabels.label(selection("access_id", ""), "access_id", null)
        )
        assertEquals(
            "gpt-6.1-sol / openai",
            ModelLabels.label(selection("provider_id", "openai"), "provider_id", JSONArray())
        )
        val accesses =
            JSONArray().put(JSONObject().put("id", "factory-openai-123").put("name", " "))
        assertEquals(
            "gpt-6.1-sol",
            ModelLabels.label(selection("access_id", "factory-openai-123"), "access_id", accesses)
        )
        assertEquals(
            "gpt-6.1-sol",
            ModelLabels.label(selection("provider_id", "factory-openai-123"), "provider_id", null)
        )
        assertEquals(
            "gpt-6.1-sol",
            ModelLabels.label(
                selection("provider_id", "factory-openai-123"),
                "provider_id",
                JSONArray()
            )
        )
        assertEquals(
            "OpenAI Sub", ModelLabels.label(
                JSONObject().put("provider_id", "factory-openai-123"),
                "provider_id",
                JSONArray().put(
                    JSONObject().put("id", "factory-openai-123").put("name", "OpenAI Sub")
                )
            )
        )
    }

    @Test
    fun identicalNamesDoNotConflateDifferentAccesses() {
        val first = selection("access_id", "first")
        val second = selection("access_id", "second")
        val accesses = JSONArray()
            .put(JSONObject().put("id", "first").put("name", "OpenAI Sub"))
            .put(JSONObject().put("id", "second").put("name", "OpenAI Sub"))
        assertEquals(
            ModelLabels.label(first, "access_id", accesses),
            ModelLabels.label(second, "access_id", accesses)
        )
        assertFalse(ModelLabels.sameSelection(first, second))
        assertTrue(ModelLabels.sameSelection(first, JSONObject(first.toString())))
        assertFalse(
            ModelLabels.sameSelection(
                first,
                JSONObject(first.toString()).put("model_id", "other")
            )
        )
        assertFalse(ModelLabels.sameSelection(first, null))
    }
}

