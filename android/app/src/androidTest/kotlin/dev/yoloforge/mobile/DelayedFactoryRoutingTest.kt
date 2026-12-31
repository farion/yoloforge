package dev.yoloforge.mobile

import java.util.concurrent.Callable
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class DelayedFactoryRoutingTest {
    @Test
    fun navigationMetadataCannotConsumeTheForegroundViewGate() {
        val route = "POST " + Api.VIEW_PATH
        val executor = Executors.newSingleThreadExecutor()
        try {
            DelayedFactory().use { factory ->
                factory.reply(route, 200, "{\"projects\":[]}")
                val api = Api(factory.endpoint(), null)
                factory.hold(route, 200, "{\"projects\":[]}").use { gate ->
                    api.request(
                        "POST",
                        Api.VIEW_PATH,
                        JSONObject().put("view", "metadata").put("navigation_project", "demo"),
                    )
                    assertEquals(0, factory.count(route).toLong())
                    assertEquals(1, factory.count(route + "#navigation").toLong())
                    val foreground =
                        executor.submit<JSONObject>(
                            Callable {
                                api.request(
                                    "POST",
                                    Api.VIEW_PATH,
                                    JSONObject().put("view", "overview").put("project", "demo"),
                                )
                            }
                        )
                    gate.await()
                    gate.assertSingleRequest()
                    assertEquals(
                        "overview",
                        JSONObject(requireNotNull(gate.body)).getString("view"),
                    )
                    gate.close()
                    assertNotNull(foreground.get(5, TimeUnit.SECONDS))
                }
            }
        } finally {
            executor.shutdownNow()
        }
    }
}
