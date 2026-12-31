package dev.yoloforge.mobile

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.android.filament.utils.Manipulator
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Runs native Filament and real Android multitouch dispatch on an isolated test device. */
class GlbTouchTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun invalidGlbReportsAnErrorAndKeepsDownloadAvailable() {
        lateinit var context: android.content.Context
        compose.setContent {
            context = androidx.compose.ui.platform.LocalContext.current
            Text("Existing screen")
        }
        lateinit var dialog: GlbPreviewDialog
        var saved = 0
        compose.runOnIdle {
            dialog = GlbPreviewDialog(context, "broken.glb", { true }, { saved++ }, {})
            dialog.show()
            dialog.load { "invalid GLB".toByteArray() }
        }
        try {
            val error =
                context.getString(R.string.glb_failed, context.getString(R.string.glb_invalid))
            compose.waitUntil(10_000) {
                compose.onAllNodesWithText(error).fetchSemanticsNodes().isNotEmpty()
            }
            compose.onNodeWithText(error).assertIsDisplayed()
            compose.onNodeWithText(context.getString(R.string.preview_save)).performClick()
            compose.runOnIdle {
                assertEquals(1, saved)
                assertEquals(-1, dialog.window!!.attributes.height)
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun rendersAndHandlesOrbitPinchPanAndReset() {
        var ready by mutableStateOf(false)
        var failure by mutableStateOf<String?>(null)
        lateinit var surface: GlbSurface
        compose.setContent {
            val lifecycle = LocalLifecycleOwner.current.lifecycle
            AndroidView(
                factory = { context ->
                    GlbSurface(context).also {
                        surface = it
                        it.bind(lifecycle, triangle(), { ready = true }) { detail ->
                            failure = detail
                        }
                    }
                },
                modifier = Modifier.fillMaxSize().testTag("model"),
            )
            failure?.let { Text(it) }
        }
        compose.waitUntil(30_000) { compose.runOnIdle { ready || failure != null } }
        compose.runOnIdle { assertNull(failure) }
        // Check the presented screen, including native rendering, not Compose's bitmap cache.
        var pixelSummary = ""
        try {
            compose.waitUntil(5_000) {
                val screen =
                    androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
                        .uiAutomation
                        .takeScreenshot() ?: return@waitUntil false
                val bitmap = android.graphics.Bitmap.createScaledBitmap(screen, 100, 100, false)
                val pixels = IntArray(100 * 100)
                bitmap.getPixels(pixels, 0, 100, 0, 0, 100, 100)
                pixelSummary =
                    "max red=${pixels.maxOf { android.graphics.Color.red(it) }}, " +
                        "max red-green=${pixels.maxOf { android.graphics.Color.red(it) - android.graphics.Color.green(it) }}, " +
                        "sample=${pixels.distinct().take(10)}"
                val visible =
                    pixels.any {
                        android.graphics.Color.red(it) > 80 &&
                            android.graphics.Color.red(it) > android.graphics.Color.green(it) + 20
                    }
                bitmap.recycle()
                screen.recycle()
                visible
            }
        } catch (timeout: ComposeTimeoutException) {
            val directory =
                androidx.test.platform.app.InstrumentationRegistry.getArguments()
                    .getString("additionalTestOutputDir")
            if (directory != null) {
                val image =
                    androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
                        .uiAutomation
                        .takeScreenshot()
                java.io
                    .File(directory, "glb-preview.png")
                    .also { it.parentFile?.mkdirs() }
                    .outputStream()
                    .use { image.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
                image.recycle()
            }
            val native =
                compose.runOnIdle {
                    val viewer =
                        GlbSurface::class
                            .java
                            .getDeclaredField("viewer")
                            .apply { isAccessible = true }
                            .get(surface) as com.google.android.filament.utils.ModelViewer
                    val helper =
                        viewer.javaClass
                            .getDeclaredField("uiHelper")
                            .apply { isAccessible = true }
                            .get(viewer) as com.google.android.filament.android.UiHelper
                    val camera = FloatArray(16)
                    viewer.camera.getModelMatrix(camera)
                    val transform = FloatArray(16)
                    viewer.asset?.let {
                        viewer.engine.transformManager.getWorldTransform(
                            viewer.engine.transformManager.getInstance(it.root),
                            transform,
                        )
                    }
                    "surface=${surface.isAvailable}, hardware=${surface.isHardwareAccelerated}, " +
                        "ready=${helper.isReadyToRender}, scene=${viewer.scene.renderableCount}, " +
                        "viewport=${viewer.view.viewport.width}x${viewer.view.viewport.height}, " +
                        "camera=${camera.toList()}, transform=${transform.toList()}"
                }
            throw AssertionError("$pixelSummary, $native", timeout)
        }
        // Inspect the library's camera controller without adding a product API solely for tests.
        val controls =
            compose.runOnIdle {
                GlbSurface::class
                    .java
                    .getDeclaredField("manipulator")
                    .apply { isAccessible = true }
                    .get(surface) as Manipulator
            }
        fun pose(): Pair<FloatArray, FloatArray> =
            compose.runOnIdle {
                val eye = FloatArray(3)
                val target = FloatArray(3)
                controls.getLookAt(eye, target, FloatArray(3))
                eye to target
            }
        // getLookAt's target is a point on the view ray, not necessarily the orbit pivot.
        fun distance(pose: Pair<FloatArray, FloatArray>): Double {
            val eye = pose.first
            return kotlin.math.sqrt(
                (eye[0] * eye[0] + eye[1] * eye[1] + (eye[2] + 4f) * (eye[2] + 4f)).toDouble()
            )
        }
        val home = pose()
        compose.onNodeWithTag("model").performTouchInput {
            swipe(center, center + Offset(120f, 60f), 400)
        }
        assertFalse("One finger rotates", home.first.contentEquals(pose().first))
        val beforeZoom = distance(pose())
        compose.onNodeWithTag("model").performTouchInput {
            pinch(
                center - Offset(60f, 0f),
                center + Offset(60f, 0f),
                center - Offset(140f, 0f),
                center + Offset(140f, 0f),
                400,
            )
        }
        val afterZoom = distance(pose())
        assertTrue("Pinch zooms: $beforeZoom -> $afterZoom", afterZoom < beforeZoom)
        val beforePan = pose().second
        compose.onNodeWithTag("model").performTouchInput {
            down(0, center - Offset(100f, 0f))
            down(1, center + Offset(100f, 0f))
            for (step in 1..10) {
                moveTo(0, center - Offset(100f, 0f) + Offset(step * 10f, step * 6f), 30)
                moveTo(1, center + Offset(100f, 0f) + Offset(step * 10f, step * 6f), 30)
            }
            up(1)
            up(0)
        }
        assertFalse("Two fingers pan", beforePan.contentEquals(pose().second))
        compose.runOnIdle { surface.reset() }
        val reset = pose()
        fun direction(pose: Pair<FloatArray, FloatArray>): List<Float> {
            val delta = pose.second.zip(pose.first).map { (target, eye) -> target - eye }
            val length = kotlin.math.sqrt(delta.sumOf { (it * it).toDouble() }).toFloat()
            return delta.map { it / length }
        }
        val homeDirection = direction(home)
        val resetDirection = direction(reset)
        for (i in 0..2) {
            assertEquals(home.first[i], reset.first[i], 0.001f)
            assertEquals(homeDirection[i], resetDirection[i], 0.001f)
        }
    }

    private fun triangle(): ByteArray {
        val json =
            """
            {"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
            "nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"material":0}]}],
            "materials":[{"doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":[1,0.2,0.1,1],"metallicFactor":0}}],
            "buffers":[{"byteLength":72}],"bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[-1,-1,0],"max":[1,1,0]},
                {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"}]}"""
                .trimIndent()
        val padded = json.padEnd((json.toByteArray().size + 3) / 4 * 4).toByteArray()
        val bin =
            floatArrayOf(-1f, -1f, 0f, 1f, -1f, 0f, 0f, 1f, 0f, 0f, 0f, 1f, 0f, 0f, 1f, 0f, 0f, 1f)
        return ByteBuffer.allocate(12 + 8 + padded.size + 8 + bin.size * 4)
            .order(ByteOrder.LITTLE_ENDIAN)
            .apply {
                put("glTF".toByteArray())
                putInt(2)
                putInt(capacity())
                putInt(padded.size)
                put("JSON".toByteArray())
                put(padded)
                putInt(bin.size * 4)
                put(byteArrayOf(66, 73, 78, 0))
                bin.forEach { putFloat(it) }
            }
            .array()
    }
}
