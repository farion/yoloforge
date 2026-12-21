package dev.yoloforge.mobile

import android.graphics.Bitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.withContext

/** Owns temporary files and decoded pixels until the visible window explicitly takes ownership. */
internal class ImagePreviewRepository(private val source: () -> PreviewBitmapSource) {
    suspend fun load(deliver: (Bitmap) -> Boolean) = withContext(FactoryOperations.previews) {
        var input: PreviewBitmapSource? = null
        var bitmap: Bitmap? = null
        var delivered = false
        try {
            runInterruptible {
                input = source()
                bitmap = decodePreviewBitmap(requireNotNull(input), 2048)
            }
            withContext(Dispatchers.Main.immediate) { delivered = deliver(requireNotNull(bitmap)) }
        } finally {
            if (!delivered) bitmap?.recycle()
            (input as? PreviewBitmapSource.Stored)?.file?.delete()
        }
    }
}
