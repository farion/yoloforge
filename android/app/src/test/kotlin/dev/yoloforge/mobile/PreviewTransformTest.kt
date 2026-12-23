package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class PreviewTransformTest {
    @Test fun zoomKeepsTheFocalPointAndClampsPan() {
        val zoomed = PreviewTransform().apply(2f, 0f, 0f, 40f, 20f, 400f, 300f)
        assertEquals(2f, zoomed.zoom, 0f)
        assertEquals(-40f, zoomed.x, 0f)
        assertEquals(-20f, zoomed.y, 0f)
        val panned = zoomed.apply(1f, 1000f, -1000f, 0f, 0f, 400f, 300f)
        assertEquals(200f, panned.x, 0f)
        assertEquals(-150f, panned.y, 0f)
    }

    @Test fun zoomHasBoundsAndFitResetsPan() {
        val zoomed = PreviewTransform().apply(100f, 500f, 500f, 0f, 0f, 400f, 300f)
        assertEquals(8f, zoomed.zoom, 0f)
        val reset = zoomed.apply(.001f, 50f, 50f, 10f, 10f, 400f, 300f)
        assertEquals(1f, reset.zoom, 0f)
        assertEquals(0f, reset.x, 0f)
        assertEquals(0f, reset.y, 0f)
    }
}
