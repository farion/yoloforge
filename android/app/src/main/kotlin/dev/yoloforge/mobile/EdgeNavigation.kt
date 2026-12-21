package dev.yoloforge.mobile

import kotlin.math.abs

/** Tracks only deliberate, single-finger swipes starting at the left edge. */
internal class EdgeNavigation {
    private var startX = 0f
    private var startY = 0f
    private var tracking = false

    fun start(x: Float, y: Float, edge: Float) {
        startX = x
        startY = y
        tracking = x >= 0 && x <= edge
    }

    fun cancel() {
        tracking = false
    }

    fun move(x: Float, y: Float, distance: Float): Boolean {
        if (!tracking) return false
        val dx = x - startX
        val dy = abs(y - startY)
        if ((dy > distance && dy >= dx) || dx < -distance) {
            cancel()
            return false
        }
        if (dx >= distance && dx > dy * 2) {
            cancel()
            return true
        }
        return false
    }
}
