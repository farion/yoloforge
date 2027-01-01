package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Thumbnail work belongs to the attachment, not to one projection of the transcript. */
internal class TranscriptThumbnailCache {
    // Reserve the largest sampled ARGB image up front, including in-flight requests.
    // Keep room for several enlarged previews so rebuilding adjacent rows can reuse them.
    private val requests =
        object : LruCache<Pair<String, Int>, ThumbnailRequest>(16 * 1024 * 1024) {
            override fun sizeOf(key: Pair<String, Int>, value: ThumbnailRequest): Int {
                val side = 2L * key.second + 1
                return (side * side * 4).coerceIn(1, Int.MAX_VALUE.toLong()).toInt()
            }
        }

    fun request(identity: String, size: Int): ThumbnailRequest {
        val key = identity to size
        return requests.get(key) ?: ThumbnailRequest().also { requests.put(key, it) }
    }
}

internal class ThumbnailRequest {
    val loadOnce = ThumbnailLoadOnce()
    var bitmap by mutableStateOf<Bitmap?>(null)
    var loading by mutableStateOf(true)
}
