package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.sizeIn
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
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
import androidx.lifecycle.findViewTreeLifecycleOwner
import androidx.lifecycle.lifecycleScope
import java.util.concurrent.Callable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible

/** Fixed placement boundary. Loading belongs to the host, never to its composition. */
internal class ImageThumbnailView(
    context: Context,
    private val name: String,
    private val open: () -> Unit,
    private val source: Callable<PreviewBitmapSource>,
) : AbstractComposeView(context) {
    internal var fitContent: Boolean = false

    constructor(
        context: Context,
        name: String,
        bytes: Callable<ByteArray>,
        open: () -> Unit,
    ) : this(context, name, open, Callable { PreviewBitmapSource.Inline(bytes.call()) })

    constructor(context: Context) : this(context, "Bild", Callable { ByteArray(0) }, {})

    private val request = ThumbnailLoadOnce()
    internal var bitmap by mutableStateOf<Bitmap?>(null)
        private set

    private var loading by mutableStateOf(true)

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        val scope = findViewTreeLifecycleOwner()?.lifecycleScope ?: return
        if (!request.claim()) return
        val target = FactoryStyle.dp(context, 80)
        scope.launch {
            var decoded: Bitmap? = null
            try {
                runInterruptible(FactoryOperations.previews) {
                    val input = source.call()
                    try {
                        decoded = ThumbnailDecoder.decode(input, target)
                    } finally {
                        (input as? PreviewBitmapSource.Stored)?.file?.delete()
                    }
                }
                bitmap = decoded
                decoded = null
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // The named preview action remains available after a decode/read failure.
            } finally {
                decoded?.recycle()
                loading = false
            }
        }
    }

    @Composable
    override fun Content() {
        YoloTheme { ImageThumbnailScreen(name, bitmap, fitContent, loading, open) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ImageThumbnailScreen(
    name: String,
    bitmap: Bitmap?,
    fitContent: Boolean = false,
    loading: Boolean = false,
    open: () -> Unit,
) {
    val surface =
        if (fitContent) {
            Modifier.sizeIn(maxWidth = 80.dp, maxHeight = 80.dp)
                .aspectRatio(bitmap?.let { it.width.toFloat() / it.height } ?: 1f)
        } else Modifier.fillMaxSize()
    TooltipBox(
        positionProvider =
            TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = { PlainTooltip { Text(name) } },
        state = rememberTooltipState(),
    ) {
        Box(
            surface
                .clip(RoundedCornerShape(4.dp))
                .background(Color(FactoryStyle.CELL))
                .semantics { contentDescription = "Bild vergrößern: $name" }
                .clickable(role = Role.Button, onClick = open)
                .padding(if (fitContent) 0.dp else 4.dp)
        ) {
            if (bitmap == null) {
                Image(
                    painterResource(R.drawable.ic_paperclip),
                    null,
                    Modifier.fillMaxSize(),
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
