package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.customview.poolingcontainer.addPoolingContainerListener
import androidx.lifecycle.findViewTreeLifecycleOwner
import androidx.lifecycle.lifecycleScope
import java.util.concurrent.Callable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible

/** Fixed placement boundary. Loading belongs to the host, never to its composition. */
internal class ImageThumbnailView(
    context: Context,
    private val name: String,
    private val open: () -> Unit,
    private val source: Callable<PreviewBitmapSource>,
    digest: String = "",
) : AbstractComposeView(context) {
    private val sampleTarget =
        transcriptPreviewSampleTarget(
            FactoryStyle.dp(context, resources.configuration.screenWidthDp)
        )
    private val sharedRequest =
        (context as? MainActivity)
            ?.takeIf { digest.isNotEmpty() }
            ?.transcriptThumbnails
            ?.request(digest, sampleTarget)

    constructor(
        context: Context,
        name: String,
        bytes: Callable<ByteArray>,
        open: () -> Unit,
        digest: String = "",
    ) : this(context, name, open, Callable { PreviewBitmapSource.Inline(bytes.call()) }, digest)

    constructor(context: Context) : this(context, "Bild", Callable { ByteArray(0) }, {})

    private val localRequest = ThumbnailRequest()
    private var decode: Job? = null
    private val request
        get() = sharedRequest ?: localRequest

    internal val bitmap: Bitmap?
        get() = request.bitmap

    init {
        addPoolingContainerListener { if (sharedRequest == null) decode?.cancel() }
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        val scope = findViewTreeLifecycleOwner()?.lifecycleScope ?: return
        val request = request
        if (!request.loadOnce.claim()) return
        decode =
            scope.launch {
                var decoded: Bitmap? = null
                try {
                    runInterruptible(FactoryOperations.previews) {
                        val input = source.call()
                        try {
                            decoded = ThumbnailDecoder.decode(input, sampleTarget)
                        } finally {
                            (input as? PreviewBitmapSource.Stored)?.file?.delete()
                        }
                    }
                    request.bitmap = decoded
                    decoded = null
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    // The named preview action remains available after a decode/read failure.
                } finally {
                    decoded?.recycle()
                    request.loading = false
                }
            }
    }

    @Composable
    override fun Content() {
        YoloTheme {
            Box(Modifier.fillMaxWidth()) {
                ImageThumbnailScreen(
                    name,
                    bitmap,
                    modifier = Modifier.transcriptPreviewSize(),
                    loading = request.loading,
                    open = open,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ImageThumbnailScreen(
    name: String,
    bitmap: Bitmap?,
    modifier: Modifier = Modifier,
    loading: Boolean = false,
    open: () -> Unit,
) {
    TooltipBox(
        positionProvider =
            TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = { PlainTooltip { Text(name) } },
        state = rememberTooltipState(),
    ) {
        Box(
            modifier
                .fillMaxSize()
                .clip(RoundedCornerShape(4.dp))
                .background(Color(FactoryStyle.CELL))
                .semantics { contentDescription = "Bild vergrößern: $name" }
                .clickable(role = Role.Button, onClick = open)
                .padding(4.dp)
        ) {
            if (bitmap == null) {
                Image(
                    painterResource(R.drawable.ic_paperclip),
                    null,
                    Modifier.size(72.dp).align(Alignment.Center),
                    contentScale = ContentScale.Fit,
                )
            } else {
                Image(
                    bitmap.asImageBitmap(),
                    null,
                    Modifier.fillMaxSize(),
                    contentScale = ContentScale.Fit,
                )
            }
            if (loading)
                LinearProgressIndicator(
                    Modifier.fillMaxWidth().align(Alignment.BottomCenter),
                    color = Color(FactoryStyle.BLUE),
                )
        }
    }
}
