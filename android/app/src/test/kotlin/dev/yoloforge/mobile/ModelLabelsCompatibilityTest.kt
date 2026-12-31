package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ModelLabelsCompatibilityTest {
    @Test
    fun providerWhitespaceUsesTheOriginalJavaRulesWithoutChangingStableIds() {
        val selection = JSONObject().put("access_id", "factory-provider").put("model_id", "model")
        val catalog =
            JSONArray().put(JSONObject().put("id", "factory-provider").put("name", "\u00a0"))
        assertEquals("model / \u00a0", ModelLabels.label(selection, "access_id", catalog))
        catalog.getJSONObject(0).put("name", "\u2003")
        assertEquals("model", ModelLabels.label(selection, "access_id", catalog))
        assertEquals("factory-provider", selection.getString("access_id"))
    }

    @Test
    fun firstCatalogEntryAndLegacyNonFactoryProviderFallbackRemainUnchanged() {
        val selection = JSONObject().put("access_id", "legacy-provider").put("model_id", "model")
        val catalog =
            JSONArray()
                .put(JSONObject().put("id", "legacy-provider").put("name", " "))
                .put(JSONObject().put("id", "legacy-provider").put("name", "Later label"))
        assertEquals("model / legacy-provider", ModelLabels.label(selection, "access_id", catalog))
        assertEquals("", ModelLabels.label(null, "access_id", catalog))
    }
}
