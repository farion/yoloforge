package dev.yoloforge.mobile

import java.io.ByteArrayInputStream
import java.util.Locale
import org.junit.Assert.*
import org.junit.Test

class PromptFilesTest {
    @Test
    fun filenamesKeepTheUtf8ByteLimitRatherThanACharacterLimit() {
        PromptFiles.validateName("ä".repeat(127) + "a")
        PromptFiles.validateName("a".repeat(255))
        for (name in
            listOf(
                null,
                "",
                "a".repeat(256),
                "ä".repeat(128),
                "a/b",
                "a\\b",
                "a\u0000b",
                "a\nb",
                "a\u0085b",
            )) {
            val error =
                assertThrows(IllegalArgumentException::class.java) {
                    PromptFiles.validateName(name)
                }
            assertEquals("Ungültiger Dateiname", error.message)
        }
        PromptFiles.validateName("Entwurf 📎.md")
    }

    @Test
    fun mimeSelectionIsLocaleIndependentAndDoesNotGuessUnsupportedTypes() {
        val previous = Locale.getDefault()
        try {
            Locale.setDefault(Locale.forLanguageTag("tr-TR"))
            val expected =
                mapOf(
                    "PDF" to "application/pdf",
                    "JSON" to "application/json",
                    "CSV" to "text/csv",
                    "MD" to "text/markdown",
                    "TXT" to "text/plain",
                    "RS" to "text/plain",
                    "PY" to "text/plain",
                    "JS" to "text/plain",
                    "TS" to "text/plain",
                    "TOML" to "text/plain",
                    "YAML" to "text/plain",
                    "YML" to "text/plain",
                    "LOG" to "text/plain",
                )
            for ((extension, type) in expected) assertEquals(
                type,
                PromptFiles.mime("Anhang.$extension"),
            )
            assertEquals("application/octet-stream", PromptFiles.mime("image.png"))
            assertEquals("application/octet-stream", PromptFiles.mime("unknown"))
            assertEquals("application/octet-stream", PromptFiles.mime("file."))
        } finally {
            Locale.setDefault(previous)
        }
    }

    @Test
    fun boundedDocumentReadAcceptsTheExactRemainingBudgetButNotOneByteMore() {
        val bytes = ByteArray(128) { it.toByte() }
        assertArrayEquals(bytes, Api.read(ByteArrayInputStream(bytes), 128))
        assertArrayEquals(byteArrayOf(), Api.read(ByteArrayInputStream(byteArrayOf()), 0))
        assertThrows(Exception::class.java) { Api.read(ByteArrayInputStream(bytes), 127) }
        assertThrows(Exception::class.java) { Api.read(ByteArrayInputStream(byteArrayOf(1)), 0) }
    }
}
