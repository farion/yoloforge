package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Thumbnail work belongs to the attachment, not to one projection of the transcript. */
internal class TranscriptThumbnailCache {
    private val requests = LruCache<Pair<String, Int>, ThumbnailRequest>(128)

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
