package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReleaseDurationProjectionTest {
    @Test
    fun durationIsShownFromSummaryAndFreshDetail() {
        val run =
            JSONObject()
                .put("status", "succeeded")
                .put("started_unix_ms", 10000)
                .put("finished_unix_ms", 75000)
                .put("runner", "runner")
        val summary =
            ReleaseLogProjection.project(null, run, true, false, false, { it }, { "date" })
        assertTrue(summary.details.contains("Dauer: 1 min 5 s"))
        val fresh = JSONObject().put("release", run).put("log", "done")
        val detail =
            ReleaseLogProjection.project(fresh, null, true, false, false, { it }, { "date" })
        assertTrue(detail.details.contains("Dauer: 1 min 5 s"))
        run.remove("finished_unix_ms")
        val legacy =
            ReleaseLogProjection.project(fresh, null, true, false, false, { it }, { "date" })
        assertFalse(legacy.details.any { it.startsWith("Dauer:") })
    }
}
