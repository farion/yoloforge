package dev.yoloforge.mobile

import android.util.Base64
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest
import java.util.Locale
import java.util.UUID
import org.json.JSONObject

/** Bounded downloads from Factory only; original attachment URIs are never fetched. */
internal object ArchiveBlobs {
    fun validate(descriptor: JSONObject) {
        val file = descriptor.getJSONObject("blob")
        UUID.fromString(descriptor.getString("command_id"))
        if (
            !file.getString("sha256").matches(Regex("[a-f0-9]{64}")) ||
                file.getLong("bytes") <= 0 ||
                file.getLong("bytes") > 64L * 1024 * 1024
        )
            throw Exception("Ungueltige Archivdatei")
    }

    fun download(api: Api, descriptor: JSONObject, cache: File): File {
        validate(descriptor)
        val file = descriptor.getJSONObject("blob")
        val child = descriptor.optBoolean("subagent_asset")
        val path =
            "/v1/commands/" +
                descriptor.getString("command_id") +
                (if (child) "/subagent-assets/" else "/files/") +
                file.getString("sha256") +
                "/"
        val temporary = File.createTempFile("archive-blob-", ".tmp", cache)
        var verified = false
        try {
            val digest = MessageDigest.getInstance("SHA-256")
            var offset = 0L
            val size = file.getLong("bytes")
            FileOutputStream(temporary).use { output ->
                while (offset < size) {
                    val chunk = api.request("GET", path + offset, null)
                    val metadata = chunk.getJSONObject("file")
                    if (chunk.getLong("offset") != offset) throw Exception("Archivoffset geaendert")
                    val keys =
                        if (child) listOf("sha256", "bytes")
                        else
                            listOf(
                                "sha256",
                                "bytes",
                                "uri",
                                "name",
                                "mime",
                                "message_id",
                                "source_revision",
                                "captured_unix_ms",
                            )
                    for (key in keys) if (file.get(key).toString() != metadata.get(key).toString())
                        throw Exception("Archividentitaet geaendert")
                    val data = chunk.getString("data")
                    if (data.length > 1398104) throw Exception("Archivblock zu gross")
                    val bytes = Base64.decode(data, Base64.NO_WRAP)
                    if (
                        bytes.isEmpty() ||
                            bytes.size > 1024 * 1024 ||
                            offset + bytes.size > size ||
                            (offset + bytes.size < size && bytes.size != 1024 * 1024)
                    )
                        throw Exception("Ungueltiger Archivblock")
                    output.write(bytes)
                    digest.update(bytes)
                    offset += bytes.size
                }
                output.fd.sync()
            }
            val hash =
                digest.digest().joinToString("") {
                    String.format(Locale.ROOT, "%02x", it.toInt() and 255)
                }
            if (hash != file.getString("sha256"))
                throw Exception("Archivdatei beschaedigt (SHA256)")
            verified = true
            return temporary
        } finally {
            if (!verified) temporary.delete()
        }
    }
}
