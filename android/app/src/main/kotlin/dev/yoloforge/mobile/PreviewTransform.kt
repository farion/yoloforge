package dev.yoloforge.mobile

/** Bounded zoom/pan, with the point under the fingers kept stationary while scaling. */
internal data class PreviewTransform(val zoom: Float = 1f, val x: Float = 0f, val y: Float = 0f) {
    fun apply(scale: Float, dx: Float, dy: Float, focusX: Float, focusY: Float, width: Float, height: Float): PreviewTransform {
        val next = (zoom * scale).coerceIn(1f, 8f)
        val ratio = next / zoom
        val boundX = width * (next - 1f) / 2f
        val boundY = height * (next - 1f) / 2f
        return PreviewTransform(next,
            ((x - focusX) * ratio + focusX + dx).coerceIn(-boundX, boundX),
            ((y - focusY) * ratio + focusY + dy).coerceIn(-boundY, boundY))
    }
}
