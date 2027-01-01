package dev.yoloforge.mobile

import android.util.Base64
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class AppLogAttachmentTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun chatSendsReadableLogBytesOnlyIfTheVisibleAttachmentIsKept() {
        val requests = mutableListOf<JSONObject>()
        lateinit var editor: SessionEditor
        val logBytes =
            requireNotNull(AppLogAttachment.render(listOf(appEntry()), listOf("private-key")))
        val fileName = "yoloforge-android.log"
        compose.setContent {
            AndroidView(
                factory = { context ->
                    editor =
                        SessionEditor(
                            context,
                            "Bitte Logs prüfen",
                            "chat-draft",
                            "/v1/directs/test/prompt",
                            "/v1/directs/test/prompt",
                            mutableListOf(),
                            mutableListOf(),
                            { _, _, _, _ -> },
                            { fail("Unexpected document picker") },
                            { _, _ -> },
                            { _, _ -> },
                            { false },
                            { target ->
                                target.addFile(
                                    PromptFiles.fromBytes(
                                        AppLogAttachment.NAME,
                                        logBytes,
                                        target.files,
                                    )
                                )
                            },
                        )
                    editor.action("Prompt senden", null, false)
                    editor.sendDelivery = { requests.add(editor.promptBody(editor.text())) }
                    editor.container
                }
            )
        }
        fun attach() {
            compose.onNodeWithContentDescription("Bilder und Dateien hinzufügen").performClick()
            compose.onNodeWithText("Logs anhängen").performClick()
            compose.onNodeWithText(fileName).assertIsDisplayed()
        }
        val send = compose.onNodeWithContentDescription("Prompt senden")
        attach()
        compose.runOnIdle { assertTrue(requests.isEmpty()) }
        send.performClick()
        compose.runOnIdle {
            val sent = requests.single()
            assertEquals("Bitte Logs prüfen", sent.getString("prompt"))
            val files = sent.getJSONArray("files")
            assertEquals(1, files.length())
            val file = files.getJSONObject(0)
            assertEquals(fileName, file.getString("name"))
            assertEquals("text/plain", file.getString("mime"))
            val decoded = Base64.decode(file.getString("data"), Base64.NO_WRAP).decodeToString()
            assertTrue(decoded.contains("Verbindung fehlgeschlagen: [redacted]"))
            assertFalse(decoded.contains("private-key"))
            editor.delivered("chat-draft", sent)
        }

        attach()
        compose.onNodeWithContentDescription("Datei entfernen: $fileName").performClick()
        compose.onNodeWithText(fileName).assertDoesNotExist()
        compose
            .onNodeWithContentDescription("OpenCode-Prompt")
            .performTextReplacement("Ohne Anhang")
        compose.runOnIdle { assertEquals(1, requests.size) }
        send.performClick()
        compose.runOnIdle {
            assertEquals("Ohne Anhang", requests.last().getString("prompt"))
            assertEquals(0, requests.last().getJSONArray("files").length())
        }
    }

    @Test
    fun renderExcludesNonAppLogsAndRedactsStoredCredentialsAgain() {
        val factory = appEntry().copy(source = "Factory", message = "server-only")
        val runner = appEntry().copy(source = "runner:1", message = "runner-only")
        assertNull(AppLogAttachment.render(listOf(factory, runner), emptyList()))
        val app =
            appEntry()
                .copy(
                    message =
                        """{"password":"one\"two","apiKey":"private-api"}""" +
                            "\n" +
                            "Authorization: Bearer private-token\nhttps://user:private-pass@factory.test"
                )
        val text =
            requireNotNull(AppLogAttachment.render(listOf(factory, app, runner), emptyList()))
                .decodeToString()
        for (secret in listOf("one", "two", "private-", "user:", "server-only", "runner-only")) {
            assertFalse(secret, text.contains(secret))
        }
        assertTrue(text.contains("[Android]"))
        assertTrue(text.contains("factory.test"))
    }

    @Test
    fun generatedFileUsesTheExistingFileCountAndByteBudget() {
        val full = PromptFiles.fromBytes("existing.txt", ByteArray(4 * 1024 * 1024), emptyList())
        val tiny = PromptFiles.fromBytes("tiny.txt", byteArrayOf(1), emptyList())
        val bytes = "line".encodeToByteArray()
        for (files in listOf(listOf(full), List(16) { tiny })) {
            val before = files.toList()
            assertThrows(IllegalArgumentException::class.java) {
                PromptFiles.fromBytes(AppLogAttachment.NAME, bytes, files)
            }
            assertEquals(before, files)
        }
    }

    private fun appEntry() =
        ComponentLog.Entry(
            1,
            ComponentLog.GUI,
            "Verbindung fehlgeschlagen: private-key",
            1,
            "log.message",
        )
}
