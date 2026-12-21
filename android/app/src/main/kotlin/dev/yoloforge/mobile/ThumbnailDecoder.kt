package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.BitmapFactory

/** Shared bounded sampling policy; callers retain their different inline/archive byte limits. */
internal object ThumbnailSampling {
    fun sample(width: Int, height: Int, target: Int): Int? {
        if (width !in 1..8192 || height !in 1..8192 || target <= 0) return null
        var sample = 1
        while (maxOf(width, height) / sample > target.toLong() * 2) sample *= 2
        return sample
    }
}

internal object ThumbnailDecoder {
    fun decode(bytes: ByteArray, target: Int): Bitmap? {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        val sample = ThumbnailSampling.sample(options.outWidth, options.outHeight, target) ?: return null
        options.inJustDecodeBounds = false
        options.inSampleSize = sample
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    }
}

/** A host can detach and reattach, but rendering it again is never another byte-source request. */
internal class ThumbnailLoadOnce {
    private var started = false

    fun claim(): Boolean {
        if (started) return false
        started = true
        return true
    }
}
