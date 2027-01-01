package dev.yoloforge.mobile

import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.net.Uri
import android.util.Base64
import androidx.core.graphics.createBitmap
import java.io.ByteArrayOutputStream
import org.json.JSONArray
import org.json.JSONObject

/** Draft-only alternate data never crosses the submission boundary. */
internal object ClipboardImages {
    private const val ALTERNATE = "_clipboard_alternate"
    private const val ORIGINAL = "_clipboard_original_selected"

    fun read(resolver: ContentResolver, uri: Uri): JSONObject {
        val images = mutableListOf<JSONObject>()
        DocumentAttachments(resolver).appendImage(uri, images)
        val source = images.single()
        return prepare(source)
    }

    fun prepare(source: JSONObject): JSONObject {
        val bytes = Base64.decode(source.getString("data"), Base64.NO_WRAP)
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth !in 1..8192 || bounds.outHeight !in 1..8192)
            throw ClipboardImageFailure(R.string.clipboard_image_dimensions)
        val bitmap =
            (BitmapFactory.decodeByteArray(
                bytes,
                0,
                bytes.size,
                BitmapFactory.Options().apply { inScaled = false },
            ) ?: throw ClipboardImageFailure(R.string.clipboard_image_decode))
        try {
            val rgb = createBitmap(bitmap.width, bitmap.height)
            try {
                Canvas(rgb).apply {
                    drawColor(Color.WHITE)
                    drawBitmap(bitmap, 0f, 0f, null)
                }
                val jpeg = ByteArrayOutputStream()
                check(rgb.compress(Bitmap.CompressFormat.JPEG, 85, jpeg))
                val extension =
                    when (source.getString("mime")) {
                        "image/png" -> "png"
                        "image/jpeg" -> "jpg"
                        "image/gif" -> "gif"
                        "image/webp" -> "webp"
                        else -> error("Unsupported clipboard image")
                    }
                source.put("name", "clipboard.$extension")
                return JSONObject()
                    .put("name", "clipboard.jpg")
                    .put("mime", "image/jpeg")
                    .put("data", Base64.encodeToString(jpeg.toByteArray(), Base64.NO_WRAP))
                    .put(ALTERNATE, source)
                    .put(ORIGINAL, false)
            } finally {
                rgb.recycle()
            }
        } finally {
            bitmap.recycle()
        }
    }

    fun originalSelected(image: JSONObject): Boolean? =
        if (image.has(ALTERNATE)) image.getBoolean(ORIGINAL) else null

    fun select(image: JSONObject, original: Boolean) {
        if (originalSelected(image) == null || originalSelected(image) == original) return
        val alternate = image.getJSONObject(ALTERNATE)
        val previous = wire(image)
        for (key in listOf("name", "mime", "data")) image.put(key, alternate.getString(key))
        image.put(ALTERNATE, previous).put(ORIGINAL, original)
    }

    fun wire(image: JSONObject): JSONObject =
        JSONObject()
            .put("name", image.getString("name"))
            .put("mime", image.getString("mime"))
            .put("data", image.getString("data"))

    fun wire(images: List<JSONObject>): JSONArray = JSONArray(images.map(::wire))

    fun selected(images: JSONArray?): JSONArray =
        JSONArray(
            (0 until (images?.length() ?: 0)).map { index ->
                val value = images!!.get(index)
                if (value is JSONObject && value.has(ALTERNATE)) wire(value) else value
            }
        )

    fun retainedDraft(draft: JSONObject?, ticket: JSONObject?): JSONObject? {
        if (draft == null || ticket == null || ticket.optString("id").isEmpty()) return null
        val images = draft.optJSONArray("images") ?: return null
        if ((0 until images.length()).none { images.optJSONObject(it)?.has(ALTERNATE) == true })
            return null
        return JSONObject(draft.toString()).put("ticket", ticket).put("edit_token", JSONObject.NULL)
    }
}

internal class ClipboardImageFailure(val text: Int) : RuntimeException()
