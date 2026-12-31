package dev.yoloforge.mobile

import android.util.Base64
import java.security.MessageDigest
import java.util.Locale
import org.json.JSONArray
import org.json.JSONObject

/** Archive bytes are untrusted. Never fetch referenced URLs or use names as local paths. */
internal object ArchiveContent {
    const val KEY = "__yoloforge_files_v1"
    const val LIMIT = 4 * 1024 * 1024

    fun bytes(file: JSONObject): ByteArray {
        if (file.optString("status") != "captured") throw Exception("Anhang nicht verfuegbar")
        val data = file.getString("data")
        if (data.length > ((LIMIT + 2) / 3) * 4) throw Exception("Anhang groesser als 4 MiB")
        val bytes = Base64.decode(data, Base64.NO_WRAP)
        if (bytes.size > LIMIT || digest(bytes) != file.getString("sha256"))
            throw Exception("Anhang beschaedigt (SHA256)")
        return bytes
    }

    private fun digest(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") {
            String.format(Locale.ROOT, "%02x", it.toInt() and 255)
        }

    fun safeName(name: String): String {
        val safe = name.replace(Regex("[^\\p{L}\\p{N}._-]"), "_")
        return if (safe.isEmpty() || safe == "." || safe == "..") "attachment.bin"
        else safe.take(160)
    }

    fun files(message: JSONObject): ArrayList<JSONObject> {
        val out = ArrayList<JSONObject>()
        message.optJSONArray(KEY)?.let { stored ->
            if (stored.length() > 16) throw Exception("Ungueltiger Anhangindex")
            for (i in 0 until stored.length()) out.add(stored.getJSONObject(i))
        }
        inline(message, out, 0)
        return out
    }

    private fun inline(value: Any, out: ArrayList<JSONObject>, depth: Int) {
        if (depth > 32 || out.size >= 32) return
        when (value) {
            is JSONObject -> {
                val mime = value.optString("mime")
                val uri = value.optString("uri")
                var data: String? = null
                if (mime.isNotEmpty()) {
                    val split = uri.indexOf(";base64,")
                    if (uri.startsWith("data:") && split >= 0) data = uri.substring(split + 8)
                    else if (value.opt("data") is String) data = value.getString("data")
                }
                if (data != null) {
                    val file =
                        JSONObject()
                            .put("name", value.optString("name", "attachment.bin"))
                            .put("mime", mime)
                            .put("status", "invalid_inline_data_or_over_limit")
                    if (data.length <= ((LIMIT + 2) / 3) * 4)
                        try {
                            val bytes = Base64.decode(data, Base64.NO_WRAP)
                            if (bytes.size <= LIMIT)
                                file
                                    .put("status", "captured")
                                    .put("data", data)
                                    .put("sha256", digest(bytes))
                        } catch (_: IllegalArgumentException) {}
                    out.add(file)
                }
                for (key in value.keys()) if (key != KEY) inline(value.get(key), out, depth + 1)
            }
            is JSONArray -> for (i in 0 until value.length()) inline(value.get(i), out, depth + 1)
        }
    }

    fun render(message: JSONObject): String = (display(message, 0) as JSONObject).toString(2)

    private fun display(value: Any, depth: Int): Any {
        if (depth > 32) return "[Verschachtelungsgrenze]"
        return when (value) {
            is JSONObject ->
                JSONObject().also { out ->
                    for (key in value.keys()) {
                        if (key == KEY) continue
                        val child = value.get(key)
                        val binary =
                            (key == "data" && value.has("mime")) ||
                                (key == "uri" && child is String && child.startsWith("data:"))
                        out.put(
                            key,
                            if (binary) "[Binaeranhang separat speichern]"
                            else display(child, depth + 1),
                        )
                    }
                }
            is JSONArray ->
                JSONArray().also { out ->
                    for (i in 0 until value.length()) out.put(display(value.get(i), depth + 1))
                }
            else -> value
        }
    }
}
