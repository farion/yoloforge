package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.function.ThrowingRunnable

class ModelCatalogTest {
    private fun settings(name: String?): JSONObject {
        return JSONObject()
            .put(
                "accesses",
                JSONArray().put(JSONObject().put("id", "factory-openai-123").put("name", name)),
            )
    }

    private fun label(snapshot: JSONObject): String {
        return ModelLabels.label(
            JSONObject().put("model_id", "gpt-6.1-sol").put("provider_id", "factory-openai-123"),
            "provider_id",
            snapshot.optJSONArray("_model_accesses"),
        )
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
                ModelCatalog.Reader {
                    reads++
                    settings("OpenAI Sub")
                },
            )
            assertEquals("gpt-6.1-sol / OpenAI Sub", label(view.snapshot))
        }
        val renamed = JSONObject()
        assertEquals(1, reads)
        client.invalidate()
        client.attach(renamed, ModelCatalog.Reader { settings("Work account") })
        assertEquals("gpt-6.1-sol / Work account", label(renamed))
    }

    @Test
    fun failedReadsRetainNamesButSuccessfulDeletionClearsThem() {
        val client = ModelCatalog()
        client.attach(JSONObject(), ModelCatalog.Reader { settings("OpenAI Sub") })
        val failed = JSONObject()
        client.invalidate()
        client.attach(failed, ModelCatalog.Reader { throw IOException("offline") })
        assertEquals("gpt-6.1-sol / OpenAI Sub", label(failed))
        client.invalidate()
        client.attach(failed, ModelCatalog.Reader { JSONObject() })
        assertEquals("gpt-6.1-sol / OpenAI Sub", label(failed))
        client.invalidate()
        client.attach(failed, ModelCatalog.Reader { JSONObject().put("accesses", JSONArray()) })
        assertEquals("gpt-6.1-sol", label(failed))
        client.invalidate()
        client.attach(failed, ModelCatalog.Reader { settings("OpenAI Sub") })
        client.invalidate()
        client.attach(failed, ModelCatalog.Reader { null })
        assertEquals("gpt-6.1-sol", label(failed))
    }

    @Test
    fun separateClientsDoNotShareNames() {
        val first = ModelCatalog()
        val second = ModelCatalog()
        first.attach(JSONObject(), ModelCatalog.Reader { settings("Private account") })
        val snapshot = JSONObject()
        second.attach(snapshot, ModelCatalog.Reader { throw IOException("offline") })
        assertEquals("gpt-6.1-sol", label(snapshot))
    }

    @Test
    fun cancellationIsNotSwallowed() {
        val client = ModelCatalog()
        assertThrows<InterruptedException>(
            InterruptedException::class.java,
            ThrowingRunnable {
                client.attach(JSONObject(), ModelCatalog.Reader { throw InterruptedException() })
            },
        )
    }
}
