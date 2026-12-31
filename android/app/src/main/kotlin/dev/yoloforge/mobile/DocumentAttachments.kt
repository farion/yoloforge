package dev.yoloforge.mobile

import android.content.ContentResolver
import android.net.Uri
import android.util.Base64
import org.json.JSONObject

internal object AttachmentImageLimits {
    const val BYTES = 4 * 1024 * 1024
    val types = setOf("image/png", "image/jpeg", "image/gif", "image/webp")

    fun validate(count: Int, mime: String?) {
        validateCount(count)
        validateType(mime)
    }

    fun validateCount(count: Int) {
        check(count < 4) { "Maximal vier Bilder" }
    }

    fun validateType(mime: String?) {
        check(mime in types) { "PNG, JPEG, GIF oder WebP verwenden" }
    }

    fun validateTotal(bytes: Long) {
        check(bytes <= BYTES) { "Bilder zusammen maximal 4 MiB" }
    }
}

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
        val bytes = input.use { Api.read(it, AttachmentImageLimits.BYTES) }
        val total =
            images.sumOf { Base64.decode(it.getString("data"), Base64.NO_WRAP).size.toLong() } +
                bytes.size
        AttachmentImageLimits.validateTotal(total)
        images.add(
            JSONObject()
                .put("name", "image-${images.size + 1}")
                .put("mime", mime)
                .put("data", Base64.encodeToString(bytes, Base64.NO_WRAP))
        )
    }
}
