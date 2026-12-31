package dev.yoloforge.mobile

import android.graphics.BitmapFactory
import java.io.Closeable
import java.io.File
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.withContext

/** Keeps the original available for region decoding, including after the initial fit view. */
internal class PreviewImage(val file: File, val width: Int, val height: Int) : Closeable {
    private val references = AtomicInteger(1)
    private val closed = AtomicBoolean(false)

    fun retain(): Closeable {
        check(!closed.get())
        references.incrementAndGet()
        val released = AtomicBoolean(false)
        return Closeable { if (released.compareAndSet(false, true)) release() }
    }

    private fun release() {
        if (references.decrementAndGet() == 0) file.delete()
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) release()
    }
}

internal class ImagePreviewRepository(
    private val cache: File,
    private val source: () -> PreviewBitmapSource,
) {
    suspend fun load(deliver: (PreviewImage) -> Boolean) =
        withContext(FactoryOperations.previews) {
            var file: File? = null
            var delivered = false
            try {
                val image = runInterruptible {
                    file =
                        when (val input = source()) {
                            is PreviewBitmapSource.Stored -> input.file
                            is PreviewBitmapSource.Inline ->
                                File.createTempFile("image-viewer-", ".image", cache).also {
                                    file = it
                                    it.writeBytes(input.bytes)
                                }
                        }
                    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                    requireNotNull(file).inputStream().use {
                        BitmapFactory.decodeStream(it, null, options)
                    }
                    if (options.outWidth <= 0 || options.outHeight <= 0)
                        throw IOException("Invalid image header")
                    if (options.outMimeType == "image/gif") {
                        // Android's region decoder cannot read GIF. Preserve the existing
                        // first-frame behavior, but materialize lossless original-size PNG
                        // pixels rather than silently dropping GIF support or subsampling.
                        val budget = minOf(64L * 1024 * 1024, Runtime.getRuntime().maxMemory() / 4)
                        if (options.outWidth.toLong() * options.outHeight * 4 > budget) {
                            throw IOException("GIF frame exceeds the image decoder memory budget")
                        }
                        val input = requireNotNull(file)
                        val converted = File.createTempFile("image-viewer-frame-", ".png", cache)
                        var materialized = false
                        try {
                            val bitmap =
                                input.inputStream().use { BitmapFactory.decodeStream(it) }
                                    ?: throw IOException("Invalid GIF frame")
                            try {
                                converted.outputStream().buffered().use {
                                    if (
                                        !bitmap.compress(
                                            android.graphics.Bitmap.CompressFormat.PNG,
                                            100,
                                            it,
                                        )
                                    ) {
                                        throw IOException("Could not materialize GIF frame")
                                    }
                                }
                            } finally {
                                bitmap.recycle()
                            }
                            file = converted
                            materialized = true
                        } catch (failure: OutOfMemoryError) {
                            throw IOException(
                                "Insufficient memory for the original GIF frame",
                                failure,
                            )
                        } finally {
                            if (!materialized) converted.delete()
                            input.delete()
                        }
                    }
                    PreviewImage(requireNotNull(file), options.outWidth, options.outHeight)
                }
                withContext(Dispatchers.Main.immediate) { delivered = deliver(image) }
            } finally {
                if (!delivered) file?.delete()
            }
        }
}
