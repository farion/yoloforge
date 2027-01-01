package dev.yoloforge.mobile

import android.content.ContentResolver
import android.net.Uri
import android.util.Base64
import org.json.JSONObject

/** Explicit attachment intake; construction and rendering never read the ContentResolver. */
internal class DocumentAttachments(private val resolver: ContentResolver) {
    fun append(uri: Uri, pictures: MutableList<JSONObject>, files: MutableList<JSONObject>) {
        if (resolver.getType(uri) in AttachmentImageLimits.types) appendImage(uri, pictures)
        else files.add(PromptFiles.read(resolver, uri, files))
    }

    fun appendImage(uri: Uri, images: MutableList<JSONObject>) {
        AttachmentImageLimits.validateCount(images.size)
        val mime = resolver.getType(uri)
        AttachmentImageLimits.validateType(mime)
        val input =
            resolver.openInputStream(uri) ?: throw java.io.IOException("Missing input stream")
        val existing =
            images.sumOf { Base64.decode(it.getString("data"), Base64.NO_WRAP).size.toLong() }
        val bytes = input.use { readImage(it, existing) }
        images.add(
            JSONObject()
                .put("name", "image-${images.size + 1}")
                .put("mime", mime)
                .put("data", Base64.encodeToString(bytes, Base64.NO_WRAP))
        )
    }

    private fun readImage(input: java.io.InputStream, existing: Long): ByteArray {
        val output = java.io.ByteArrayOutputStream()
        val buffer = ByteArray(8192)
        var total = existing
        while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            total += count
            // Count the entire stream for an accurate error without retaining oversized data.
            if (total <= AttachmentImageLimits.BYTES) output.write(buffer, 0, count)
        }
        AttachmentImageLimits.validateTotal(total)
        return output.toByteArray()
    }
}
