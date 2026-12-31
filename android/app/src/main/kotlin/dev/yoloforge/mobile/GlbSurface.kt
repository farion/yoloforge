package dev.yoloforge.mobile

import android.content.Context
import android.view.Choreographer
import android.view.MotionEvent
import android.view.TextureView
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import com.google.android.filament.IndirectLight
import com.google.android.filament.Skybox
import com.google.android.filament.utils.Manipulator
import com.google.android.filament.utils.ModelViewer
import com.google.android.filament.utils.Utils
import java.nio.ByteBuffer

/** Filament owns GLB parsing, GPU resources and the one/two-finger orbit controller. */
internal class GlbSurface(context: Context) :
    TextureView(context), DefaultLifecycleObserver, Choreographer.FrameCallback {
    private data class Binding(
        val lifecycle: Lifecycle,
        val bytes: ByteArray,
        val ready: () -> Unit,
        val failure: (String) -> Unit,
    )

    private var binding: Binding? = null
    private var viewer: ModelViewer? = null
    private var manipulator: Manipulator? = null
    private var running = false
    private var failed = false
    private var ambient: IndirectLight? = null
    private var skybox: Skybox? = null
    private var ready = false
    private var firstFrame = 0L

    fun bind(lifecycle: Lifecycle, bytes: ByteArray, ready: () -> Unit, failure: (String) -> Unit) {
        check(binding == null) { "A model surface can only be bound once" }
        binding = Binding(lifecycle, bytes, ready, failure)
        if (isAttachedToWindow) lifecycle.addObserver(this)
        initialize(width, height)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        binding?.lifecycle?.addObserver(this)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        initialize(w, h)
    }

    private fun initialize(w: Int, h: Int) {
        val source = binding ?: return
        if (w <= 0 || h <= 0 || viewer != null || failed) return
        try {
            Utils.init()
            val distance = 6f / minOf(1f, w.toFloat() / h)
            val controls =
                Manipulator.Builder()
                    .targetPosition(0f, 0f, -4f)
                    .orbitHomePosition(0f, 0f, distance - 4f)
                    .viewport(w, h)
                    .build(Manipulator.Mode.ORBIT)
            manipulator = controls
            val model = ModelViewer(this, manipulator = controls)
            viewer = model
            ambient =
                IndirectLight.Builder()
                    .irradiance(1, floatArrayOf(1f, 1f, 1f))
                    .intensity(30_000f)
                    .build(model.engine)
                    .also { model.scene.indirectLight = it }
            skybox =
                Skybox.Builder().color(0.08f, 0.09f, 0.11f, 1f).build(model.engine).also {
                    model.scene.skybox = it
                }
            model.loadModelGlb(ByteBuffer.wrap(source.bytes))
            val asset = requireNotNull(model.asset) { context.getString(R.string.glb_invalid) }
            require(asset.resourceUris.isEmpty()) { context.getString(R.string.glb_external) }
            val extent = asset.boundingBox.halfExtent
            require(
                asset.renderableEntities.isNotEmpty() &&
                    extent.all { it.isFinite() } &&
                    extent.max() > 0f &&
                    asset.boundingBox.center.all { it.isFinite() }
            ) {
                context.getString(R.string.glb_invalid)
            }
            model.transformToUnitCube()
        } catch (error: Exception) {
            fail(error.message.orEmpty())
        } catch (error: LinkageError) {
            fail(error.message.orEmpty())
        }
    }

    override fun onResume(owner: LifecycleOwner) {
        if (running || failed) return
        running = true
        Choreographer.getInstance().postFrameCallback(this)
    }

    override fun onPause(owner: LifecycleOwner) {
        stop()
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!running) return
        try {
            viewer?.let { model ->
                if (firstFrame == 0L) firstFrame = frameTimeNanos
                model.render(frameTimeNanos)
                if (!ready && model.progress >= 1f) {
                    ready = true
                    binding?.ready?.invoke()
                }
                check(ready || frameTimeNanos - firstFrame < 30_000_000_000L) {
                    context.getString(R.string.glb_resource_failed)
                }
            }
        } catch (error: Exception) {
            fail(error.message.orEmpty())
            return
        }
        Choreographer.getInstance().postFrameCallback(this)
    }

    fun reset() {
        manipulator?.let { it.jumpToBookmark(it.homeBookmark) }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        viewer?.onTouchEvent(event)
        if (event.actionMasked == MotionEvent.ACTION_UP) performClick()
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    private fun stop() {
        running = false
        firstFrame = 0L
        Choreographer.getInstance().removeFrameCallback(this)
    }

    private fun fail(detail: String) {
        failed = true
        stop()
        // Avoid changing Compose content during AndroidView layout.
        post { binding?.failure?.invoke(detail) }
    }

    override fun onDetachedFromWindow() {
        stop()
        binding?.lifecycle?.removeObserver(this)
        viewer?.let { model ->
            ambient?.let {
                model.scene.indirectLight = null
                model.engine.destroyIndirectLight(it)
            }
            skybox?.let {
                model.scene.skybox = null
                model.engine.destroySkybox(it)
            }
        }
        ambient = null
        skybox = null
        // ModelViewer's detach listener destroys its engine and all owned GPU resources.
        super.onDetachedFromWindow()
        viewer = null
        manipulator = null
    }
}
