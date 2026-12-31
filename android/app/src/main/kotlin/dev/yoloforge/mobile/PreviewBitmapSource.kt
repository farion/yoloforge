package dev.yoloforge.mobile

import java.io.File

/** A stored archive blob has no inline bytes; represent those alternatives explicitly. */
internal sealed interface PreviewBitmapSource {
    data class Stored(val file: File) : PreviewBitmapSource

    data class Inline(val bytes: ByteArray) : PreviewBitmapSource

    companion object {
        fun from(file: File?, inline: ByteArray?): PreviewBitmapSource {
            require((file == null) != (inline == null)) { "Exactly one image source is required" }
            return if (file != null) Stored(file) else Inline(requireNotNull(inline))
        }
    }
}
