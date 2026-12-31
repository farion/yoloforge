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

    fun read(resolver: ContentResolver, uri: Uri, files: List<JSONObject>): JSONObject {
        require(files.size < 16) { "Maximal 16 Dateien" }
        val name =
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            }
        validateName(name)
        var remaining = MAX_BYTES
        for (file in files) remaining -= Base64.decode(file.getString("data"), Base64.NO_WRAP).size
        val bytes =
            resolver.openInputStream(uri).use {
                require(it != null && remaining >= 0) { "Datei nicht lesbar" }
                Api.read(it, remaining)
            }
        return JSONObject()
            .put("name", name)
            .put("mime", mime(requireNotNull(name)))
            .put("data", Base64.encodeToString(bytes, Base64.NO_WRAP))
    }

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
