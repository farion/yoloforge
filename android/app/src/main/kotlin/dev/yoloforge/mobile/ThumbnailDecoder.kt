package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.BitmapFactory

/** Shared bounded sampling policy; callers retain their different inline/archive byte limits. */
internal object ThumbnailSampling {
    fun sample(width: Int, height: Int, target: Int): Int? {
        if (width <= 0 || height <= 0 || target <= 0) return null
        var sample = 1
        while (maxOf(width, height) / sample > target.toLong() * 2) sample *= 2
        return sample
    }
}

internal object ThumbnailDecoder {
    fun decode(bytes: ByteArray, target: Int): Bitmap? {
        return decode(PreviewBitmapSource.Inline(bytes), target)
    }

    fun decode(source: PreviewBitmapSource, target: Int): Bitmap? {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        decodeBitmap(source, options)
        val sample =
            ThumbnailSampling.sample(options.outWidth, options.outHeight, target) ?: return null
        options.inJustDecodeBounds = false
        options.inSampleSize = sample
        return decodeBitmap(source, options)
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
