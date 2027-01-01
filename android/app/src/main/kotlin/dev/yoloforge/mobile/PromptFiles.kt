package dev.yoloforge.mobile

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Base64
import java.util.Locale
import org.json.JSONObject

/** Document intake preserves the shared 4 MiB budget and the wire representation. */
internal object PromptFiles {
    private const val MAX_BYTES = 4 * 1024 * 1024
    private const val MAX_FILES = 16

    fun read(resolver: ContentResolver, uri: Uri, files: List<JSONObject>): JSONObject {
        val remaining = remainingBytes(files)
        val name =
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            }
        validateName(name)
        val bytes =
            resolver.openInputStream(uri).use {
                requireNotNull(it) { "Datei nicht lesbar" }
                Api.read(it, remaining)
            }
        return encode(requireNotNull(name), bytes)
    }

    fun fromBytes(name: String, bytes: ByteArray, files: List<JSONObject>): JSONObject {
        validateName(name)
        require(bytes.size <= remainingBytes(files)) { "Dateien zusammen maximal 4 MiB" }
        return encode(name, bytes)
    }

    private fun remainingBytes(files: List<JSONObject>): Int {
        require(files.size < MAX_FILES) { "Maximal $MAX_FILES Dateien" }
        var remaining = MAX_BYTES
        for (file in files) remaining -= Base64.decode(file.getString("data"), Base64.NO_WRAP).size
        require(remaining >= 0) { "Dateien zusammen maximal 4 MiB" }
        return remaining
    }

    private fun encode(name: String, bytes: ByteArray): JSONObject =
        JSONObject()
            .put("name", name)
            .put("mime", mime(name))
            .put("data", Base64.encodeToString(bytes, Base64.NO_WRAP))

    internal fun validateName(name: String?) {
        require(
            !name.isNullOrEmpty() &&
                name.toByteArray(Charsets.UTF_8).size <= 255 &&
                '/' !in name &&
                '\\' !in name &&
                name.codePoints().noneMatch(Character::isISOControl)
        ) {
            "Ungültiger Dateiname"
        }
    }

    fun mime(name: String): String =
        when (name.substringAfterLast('.').lowercase(Locale.ROOT)) {
            "pdf" -> "application/pdf"
            "json" -> "application/json"
            "csv" -> "text/csv"
            "md" -> "text/markdown"
            "txt",
            "rs",
            "py",
            "js",
            "ts",
            "toml",
            "yaml",
            "yml",
            "log" -> "text/plain"
            else -> "application/octet-stream"
        }
}
