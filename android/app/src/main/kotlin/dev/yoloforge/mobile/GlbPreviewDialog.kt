package dev.yoloforge.mobile

import android.content.Context
import android.view.Window
import androidx.activity.ComponentDialog
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import java.util.concurrent.Callable
import kotlinx.coroutines.*

internal class GlbPreviewDialog(
    context: Context,
    name: String,
    private val active: () -> Boolean,
    save: () -> Unit,
    share: () -> Unit,
    external: (() -> Unit)? = null,
) : ComponentDialog(context) {
    private val reads = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var bytes by mutableStateOf<ByteArray?>(null)
    private var error by mutableStateOf<String?>(null)
    private var ready by mutableStateOf(false)
    private var surface: GlbSurface? = null
    private var requested = false

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        setCanceledOnTouchOutside(false)
        setContentView(
            ComposeView(context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent {
                    YoloTheme {
                        Surface(color = Color(FactoryStyle.PANEL)) {
                            Column(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
                                Row(Modifier.fillMaxWidth()) {
                                    Text(
                                        name,
                                        Modifier.weight(1f),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    TextButton(onClick = ::dismiss) {
                                        Text(stringResource(R.string.glb_close))
                                    }
                                }
                                FlowRow {
                                    TextButton(onClick = save) {
                                        Text(stringResource(R.string.preview_save))
                                    }
                                    TextButton(onClick = share) {
                                        Text(stringResource(R.string.preview_share))
                                    }
                                    if (external != null)
                                        TextButton(onClick = external) {
                                            Text(stringResource(R.string.preview_external))
                                        }
                                    TextButton(onClick = { surface?.reset() }) {
                                        Text(stringResource(R.string.glb_reset))
                                    }
                                }
                                Text(stringResource(R.string.glb_gestures))
                                val failure = error
                                val data = bytes
                                if (failure != null) {
                                    Text(failure, color = Color(FactoryStyle.RED))
                                } else if (data == null) {
                                    Box(Modifier.fillMaxWidth().weight(1f)) {
                                        SkeletonScreen(ContentSkeleton.Kind.HISTORY)
                                    }
                                } else {
                                    Box(Modifier.fillMaxWidth().weight(1f)) {
                                        AndroidView(
                                            factory = {
                                                GlbSurface(it).also { view ->
                                                    view.bind(lifecycle, data, { ready = true }) {
                                                        detail ->
                                                        error =
                                                            context.getString(
                                                                R.string.glb_failed,
                                                                detail,
                                                            )
                                                    }
                                                    surface = view
                                                }
                                            },
                                            modifier = Modifier.fillMaxSize(),
                                        )
                                        if (!ready) SkeletonScreen(ContentSkeleton.Kind.HISTORY)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        )
    }

    fun load(read: Callable<ByteArray>) {
        if (requested || !isShowing || !active()) return
        requested = true
        reads.launch {
            try {
                val data = runInterruptible(Dispatchers.IO) { read.call() }
                if (isShowing && active()) bytes = data
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (isShowing && active())
                    error = context.getString(R.string.glb_failed, failure.message.orEmpty())
            }
        }
    }

    override fun show() {
        super.show()
        window?.apply {
            setBackgroundDrawableResource(android.R.color.transparent)
            setLayout(-1, -1)
        }
    }

    override fun dismiss() {
        reads.cancel()
        super.dismiss()
        surface = null
        bytes = null
    }
}
