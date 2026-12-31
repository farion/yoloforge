package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.net.Uri
import android.util.Base64
import androidx.core.graphics.createBitmap
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

/**
 * Application ContentResolver boundary. Decode/crop/PNG work never runs in composition or on Main.
 */
internal class ProjectLogoRepository(private val open: (Uri) -> InputStream?) {
    suspend fun read(uri: Uri): JSONObject =
        withContext(Dispatchers.IO) {
            val bytes =
                open(uri).use { input -> bounded(requireNotNull(input) { "No image stream" }) }
            val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
            if (
                options.outWidth <= 0 ||
                    options.outHeight <= 0 ||
                    options.outMimeType !in
                        listOf("image/png", "image/jpeg", "image/webp", "image/gif")
            )
                throw IOException("Unsupported image")
            options.inSampleSize = 1
            while (max(options.outWidth, options.outHeight) / options.inSampleSize > 512) options
                .inSampleSize *= 2
            options.inJustDecodeBounds = false
            val decoded =
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
                    ?: throw IOException("Invalid image")
            try {
                val normalized = createBitmap(128, 128, Bitmap.Config.ARGB_8888)
                try {
                    val side = min(decoded.width, decoded.height)
                    val left = (decoded.width - side) / 2
                    val top = (decoded.height - side) / 2
                    Canvas(normalized)
                        .drawBitmap(
                            decoded,
                            Rect(left, top, left + side, top + side),
                            Rect(0, 0, 128, 128),
                            Paint(Paint.FILTER_BITMAP_FLAG),
                        )
                    val png = ByteArrayOutputStream()
                    if (!normalized.compress(Bitmap.CompressFormat.PNG, 100, png))
                        throw IOException("PNG encoding failed")
                    JSONObject()
                        .put("png_base64", Base64.encodeToString(png.toByteArray(), Base64.NO_WRAP))
                } finally {
                    normalized.recycle()
                }
            } finally {
                decoded.recycle()
            }
        }

    companion object {
        fun bounded(input: InputStream, limit: Int = 16 * 1024 * 1024): ByteArray {
            val source = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                if (source.size() + count > limit) throw IOException("Image exceeds $limit bytes")
                source.write(buffer, 0, count)
            }
            return source.toByteArray()
        }
    }
}
