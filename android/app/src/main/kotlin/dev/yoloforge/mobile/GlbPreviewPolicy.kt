package dev.yoloforge.mobile

internal object GlbPreviewPolicy {
    const val MAX_BYTES = 64L * 1024 * 1024

    fun select(target: String, status: String): Boolean =
        target.substringBefore('#').substringBefore('?').endsWith(".glb", ignoreCase = true) &&
            status in setOf("file", "image", "text", "not_text", "too_large")
}
