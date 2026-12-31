package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.function.ThrowingRunnable

class ModelCatalogTest {
    private fun settings(name: String) =
        FactoryModelSettings(listOf(ModelAccess("factory-openai-123", name, listOf("gpt-6.1-sol"))))

    private fun label(snapshot: JSONObject): String {
        return ModelLabels.label(
            JSONObject().put("model_id", "gpt-6.1-sol").put("provider_id", "factory-openai-123"),
            "provider_id",
            snapshot.optJSONArray("_model_accesses"),
        )
    }

    @Test
    fun snapshotKeepsDisplayNamesWhileSessionDetailsUseNativeModelIds() {
        ArchiveHttpFixture().use { http ->
            http.reply(
                "/v1/model-settings",
                json =
                    """{"accesses":[{"id":"factory-openai-123","name":"Work",
                    "models":["gpt-6.1-sol"],"details":{"gpt-6.1-sol":{"name":"Sol"}}}]}""",
            )
            val snapshot =
                JSONObject(
                    """{"session_models":{"root":{"access_id":"factory-openai-123","model_id":"gpt-6.1-sol"}}}"""
                )
            ModelCatalog().attach(snapshot, http.client::modelSettings)
            assertEquals("Sol / Work", label(snapshot))
            assertEquals(
                "gpt-6.1-sol / Default / Work",
                SessionModels.details(snapshot, JSONObject("""{"id":"root"}"""), "Default"),
            )
        }
    }

    @Test
    fun everyViewReceivesCurrentProviderNames() {
        val client = ModelCatalog()
        var reads = 0
        for (scope in arrayOf<String>("metadata", "overview", "intent", "direct")) {
            val view =
                ApiView(JSONObject().put("snapshot", JSONObject()), JSONObject().put("view", scope))
            client.attach(
                view.snapshot,
                {
                    reads++
                    settings("OpenAI Sub")
                },
            )
            assertEquals("gpt-6.1-sol / OpenAI Sub", label(view.snapshot))
        }
        val renamed = JSONObject()
        assertEquals(1, reads)
        client.invalidate()
        client.attach(renamed, { settings("Work account") })
        assertEquals("gpt-6.1-sol / Work account", label(renamed))
    }

    @Test
    fun failedReadsRetainNamesButSuccessfulDeletionClearsThem() {
        val client = ModelCatalog()
        client.attach(JSONObject(), { settings("OpenAI Sub") })
        val failed = JSONObject()
        client.invalidate()
        client.attach(failed, { throw IOException("offline") })
        assertEquals("gpt-6.1-sol / OpenAI Sub", label(failed))
        client.invalidate()
        client.attach(failed, { FactoryModelSettings.decode("{}") })
        assertEquals("gpt-6.1-sol / OpenAI Sub", label(failed))
        client.invalidate()
        client.attach(failed, { FactoryModelSettings.decode("""{"accesses":[]}""") })
        assertEquals("gpt-6.1-sol", label(failed))
        client.invalidate()
        client.attach(failed, { settings("OpenAI Sub") })
        client.invalidate()
        client.attach(failed, { null })
        assertEquals("gpt-6.1-sol", label(failed))
    }

    @Test
    fun separateClientsDoNotShareNames() {
        val first = ModelCatalog()
        val second = ModelCatalog()
        first.attach(JSONObject(), { settings("Private account") })
        val snapshot = JSONObject()
        second.attach(snapshot, { throw IOException("offline") })
        assertEquals("gpt-6.1-sol", label(snapshot))
    }

    @Test
    fun cancellationIsNotSwallowed() {
        val client = ModelCatalog()
        assertThrows<InterruptedException>(
            InterruptedException::class.java,
            ThrowingRunnable { client.attach(JSONObject(), { throw InterruptedException() }) },
        )
    }
}
