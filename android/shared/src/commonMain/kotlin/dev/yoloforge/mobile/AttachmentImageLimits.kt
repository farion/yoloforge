package dev.yoloforge.mobile

object AttachmentImageLimits {
    const val BYTES = 32 * 1024 * 1024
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
        check(bytes <= BYTES) {
            "YoloForge-Bildlimit überschritten: $bytes Bytes (${bytes.toDouble() / (1024 * 1024)} MiB) insgesamt; maximal $BYTES Bytes (32 MiB)"
        }
    }
}
