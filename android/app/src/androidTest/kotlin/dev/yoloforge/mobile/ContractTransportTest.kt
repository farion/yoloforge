package dev.yoloforge.mobile

import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.BufferedReader
import java.io.File
import java.io.IOException
import java.io.InputStreamReader
import java.io.UncheckedIOException
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.charset.StandardCharsets
import java.util.LinkedHashMap
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.stream.Collectors
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ContractTransportTest : ContractFixture() {
    @Test
    fun internetRouteDoesNotLabelPrivateMixedOrSpecialAddresses() {
        val v4 = InetAddress.getByName("8.8.8.8")
        val v6 = InetAddress.getByName("2606:4700::1")
        assertTrue(FactoryRoute.allPublic(v4, v6))
        assertFalse(FactoryRoute.allPublic())
        for (ip in
            mutableListOf<String>(
                "127.0.0.1",
                "10.0.2.2",
                "192.168.1.20",
                "100.64.1.2",
                "169.254.1.2",
                "192.0.2.1",
                "::1",
                "::ffff:192.168.1.20",
                "fc00::1",
                "2001:db8::1",
                "3fff::1",
            )) {
            val address = InetAddress.getByName(ip)
            assertFalse(ip, FactoryRoute.publicAddress(address))
            assertFalse(ip, FactoryRoute.allPublic(v4, address))
        }
        assertFalse(FactoryRoute.internet("http://127.0.0.1:1234"))
    }

    @Test
    fun apiReportsOnlyAnInternetRoute() {
        val publicRequest = Api("https://8.8.8.8", "test").open("/v1/health")
        val localRequest = Api("http://127.0.0.1:7432", "test").open("/v1/health")
        try {
            assertEquals("true", publicRequest.getRequestProperty("x-factory-client-internet"))
            assertNull(localRequest.getRequestProperty("x-factory-client-internet"))
        } finally {
            publicRequest.disconnect()
            localRequest.disconnect()
        }
    }

    @Test
    fun directOptionsLoadOnlyReadyModelsAndProjectGrantedMcps() {
        val responses = LinkedHashMap<String, String>()
        responses.put("/v1/model-settings/setup", "{\"managed\":true}")
        responses.put(
            "/v1/model-settings",
            "{\"accesses\":[{\"id\":\"ready\",\"name\":\"Fixture Provider\",\"models\":[\"fixture-model\"]},{\"id\":\"unready\",\"models\":[\"unavailable\"]}]}",
        )
        responses.put("/v1/model-settings/accesses/ready/status", "{\"state\":\"ready\"}")
        responses.put("/v1/model-settings/accesses/unready/status", "{\"state\":\"disconnected\"}")
        responses.put(
            "/v1/projects/demo/mcp/local",
            "{\"required\":[\"req\"],\"optional\":[\"opt\",\"remote\"]}",
        )
        responses.put(
            "/v1/mcp/local/choices",
            "[{\"id\":\"req\",\"name\":\"Required\"},{\"id\":\"opt\",\"name\":\"Optional\"},{\"id\":\"remote\",\"name\":\"Remote\",\"remote\":true},{\"id\":\"hidden\",\"name\":\"Not granted\"}]",
        )
        ServerSocket(0).use { server ->
            val executor = Executors.newSingleThreadExecutor()
            val responder =
                executor.submit({
                    try {
                        for (entry in responses.entries) server.accept().use { socket ->
                            socket.setSoTimeout(10000)
                            val input =
                                BufferedReader(
                                    InputStreamReader(
                                        socket.getInputStream(),
                                        StandardCharsets.UTF_8,
                                    )
                                )
                            assertEquals("GET " + entry.key + " HTTP/1.1", input.readLine())
                            var line: String?
                            while (
                                (input.readLine().also { line = it }) != null &&
                                    !requireNotNull(line).isEmpty()
                            ) {}
                            val body = entry.value.toByteArray(StandardCharsets.UTF_8)
                            socket
                                .getOutputStream()
                                .write(
                                    ("HTTP/1.1 200 OK\r\nContent-Length: " +
                                            body.size +
                                            "\r\nConnection: close\r\n\r\n")
                                        .toByteArray(StandardCharsets.UTF_8)
                                )
                            socket.getOutputStream().write(body)
                        }
                    } catch (error: IOException) {
                        throw UncheckedIOException(error)
                    }
                })
            try {
                val options =
                    DirectOptions.load(
                        Api("http://127.0.0.1:" + server.getLocalPort(), "fixture"),
                        "demo",
                    )
                responder.get(20, TimeUnit.SECONDS)
                assertEquals(2, options.models.size.toLong())
                assertEquals("fixture-model / Fixture Provider", options.models.get(1).label)
                assertEquals(3, options.mcps.size.toLong())
                assertTrue(options.mcps.get(0).required)
                val defaults =
                    options.selection("runner", 0, mutableListOf<String>("opt", "remote"))
                assertTrue(defaults.isNull("model"))
                assertTrue(defaults.isNull("optional_mcps"))
                val selection =
                    options.selection("runner", 1, mutableListOf<String>("req", "remote", "hidden"))
                assertEquals("ready", selection.getJSONObject("model").getString("access_id"))
                assertEquals(
                    "fixture-model",
                    selection.getJSONObject("model").getString("model_id"),
                )
                assertEquals("[\"remote\"]", selection.getJSONArray("optional_mcps").toString())
                assertEquals(
                    0,
                    options
                        .selection("runner", 0, mutableListOf<String>())
                        .getJSONArray("optional_mcps")
                        .length()
                        .toLong(),
                )
            } finally {
                executor.shutdownNow()
            }
        }
    }

    @Test
    fun releaseValuesKeepFalseZeroAndOptionalNullDistinct() {
        val checkbox = JSONObject().put("kind", "checkbox").put("required", true)
        assertEquals(false, ProjectRelease.value(checkbox, false))
        val number = JSONObject().put("kind", "number")
        assertEquals(0L, ProjectRelease.value(number, "0"))
        assertSame(JSONObject.NULL, ProjectRelease.value(number, ""))
        try {
            ProjectRelease.value(number, "Infinity")
            fail("Not a JSON number")
        } catch (expected: IllegalArgumentException) {}
        val pin = JSONObject().put("script", "one").put("manifest_blob", "manifest")
        val ready =
            JSONObject()
                .put("configuration", JSONObject().put("state", "ready").put("definition", pin))
        val changed =
            JSONObject()
                .put(
                    "configuration",
                    JSONObject()
                        .put("state", "ready")
                        .put(
                            "definition",
                            JSONObject().put("script", "one").put("manifest_blob", "other"),
                        ),
                )
        assertTrue(ProjectRelease.sameDefinition(pin, ProjectRelease.definition(ready)))
        assertFalse(ProjectRelease.sameDefinition(pin, ProjectRelease.definition(changed)))
    }

    @Test
    fun releaseFailureNoticesSkipHistoryAndDuplicatesButSurviveRestart() {
        val notices = ReleaseFailureNotices()
        assertTrue(notices.observe("factory-a", releaseSnapshot("boot-a", 10, 9)).isEmpty())
        val fresh = releaseSnapshot("boot-a", 14, 14, 12, 12, 15, 9)
        assertEquals(
            mutableListOf<Long>(12L, 14L),
            notices
                .observe("factory-a", fresh)
                .stream()
                .map<Long> { event: JSONObject? -> requireNotNull(event).optLong("sequence") }
                .collect(Collectors.toList()),
        )
        assertTrue(notices.observe("factory-a", fresh).isEmpty())
        assertTrue(notices.observe("factory-a", releaseSnapshot("boot-a", 13, 13)).isEmpty())
        assertEquals(
            1,
            notices.observe("factory-a", releaseSnapshot("boot-b", 16, 16)).size.toLong(),
        )
        assertTrue(notices.observe("factory-b", fresh).isEmpty())
    }

    @Test
    fun updateTransportAndChecksumRejectForeignAssets() {
        val hash = Updates.digest(byteArrayOf(0, 1, 2))
        assertEquals(hash, Updates.checksum(hash + "  yoloforge.apk\n", "yoloforge.apk"))
        try {
            Updates.checksum(hash + "  other.apk", "yoloforge.apk")
            fail("Foreign checksum filename")
        } catch (expected: Exception) {}
        for (url in
            mutableListOf<String>(
                "http://github.com/file",
                "https://user:token@github.com/file",
                "https://evil.example/file",
                "file:///data/private",
            )) {
            try {
                Updates.download(url, 1024)
                fail("Untrusted update transport")
            } catch (expected: Exception) {}
        }
        val context = requireNotNull(getInstrumentation()).getTargetContext()
        try {
            Updates.verify(context, File(context.getApplicationInfo().sourceDir))
            fail("Installed version accepted as upgrade")
        } catch (expected: Exception) {}
    }

    @Test
    fun testVaultAndEndpointPolicy() {
        val context = requireNotNull(getInstrumentation()).getTargetContext()
        val vault = Vault(context)
        vault.put("contract-test", JSONObject().put("secret", "sensitive-test-value"))
        assertEquals(
            "sensitive-test-value",
            requireNotNull(Vault(context).get("contract-test")).getString("secret"),
        )
        assertFalse(
            requireNotNull(context.getSharedPreferences("vault", 0).getString("contract-test", ""))
                .contains("sensitive-test-value")
        )
        vault.put("contract-test", null)
        assertEquals("https://factory.example", Api.normalize("https://factory.example/"))
        for (bad in
            mutableListOf<String>(
                "http://factory.example",
                "https://user:secret@factory.example",
                "https://factory.example/?token=secret",
                "file:///data/private",
            )) {
            try {
                Api(bad, "token")
                fail("Accepted unsafe endpoint")
            } catch (expected: Exception) {}
        }
    }
}
