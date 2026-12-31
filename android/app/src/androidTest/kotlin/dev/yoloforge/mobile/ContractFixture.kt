package dev.yoloforge.mobile

import android.app.Instrumentation
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*

abstract class ContractFixture {
    protected fun getInstrumentation(): Instrumentation? {
        return InstrumentationRegistry.getInstrumentation()
    }

    protected fun releaseSnapshot(boot: String?, cursor: Long, vararg sequences: Long): JSONObject {
        val failures = JSONArray()
        for (sequence in sequences) failures.put(
            JSONObject().put("sequence", sequence).put("project", "demo")
        )
        return JSONObject()
            .put("boot_id", boot)
            .put("event_cursor", cursor)
            .put("release_failures", failures)
    }

    // Table wrapping, patch syntax, publication, Factory disclosure and orchestrator
    // JSON contracts moved to TranscriptIntegrationComposeTest with an attached host.
    protected fun collectLabels(view: View?, labels: MutableList<TextView>) {
        if (view is TextView) labels.add(view)
        if (view is ViewGroup)
            for (i in 0..<view.getChildCount()) collectLabels(view.getChildAt(i), labels)
    }
}
