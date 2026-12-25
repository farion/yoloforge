package dev.yoloforge.mobile

import android.app.Instrumentation
import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.BufferedReader
import java.io.EOFException
import java.io.File
import java.io.IOException
import java.io.InputStreamReader
import java.io.UncheckedIOException
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.charset.StandardCharsets
import java.util.ArrayList
import java.util.Collections
import java.util.LinkedHashMap
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.stream.Collectors
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

abstract class ContractFixture {
    protected fun getInstrumentation(): Instrumentation? {
        return InstrumentationRegistry.getInstrumentation()
    }

    protected fun releaseSnapshot(
        boot: String?,
        cursor: Long,
        vararg sequences: Long
    ): JSONObject {
        val failures = JSONArray()
        for (sequence in sequences) failures.put(
            JSONObject().put("sequence", sequence).put("project", "demo")
        )
        return JSONObject().put("boot_id", boot).put("event_cursor", cursor)
            .put("release_failures", failures)
    }

    // Table wrapping, patch syntax, publication, Factory disclosure and orchestrator
    // JSON contracts moved to TranscriptIntegrationComposeTest with an attached host.
    protected fun collectLabels(view: View?, labels: MutableList<TextView>) {
        if (view is TextView) labels.add(view)
        if (view is ViewGroup) for (i in 0..<view.getChildCount()) collectLabels(
            view.getChildAt(i),
            labels
        )
    }
}
