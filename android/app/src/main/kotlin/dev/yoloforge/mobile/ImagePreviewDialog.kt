package dev.yoloforge.mobile

import android.content.Context
import android.view.Window
import androidx.activity.ComponentDialog
import androidx.compose.animation.core.SnapSpec
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toOffset
import kotlinx.coroutines.launch
import me.saket.telephoto.subsamplingimage.SubSamplingImage
import me.saket.telephoto.subsamplingimage.SubSamplingImageErrorReporter
import me.saket.telephoto.subsamplingimage.SubSamplingImageSource
import me.saket.telephoto.subsamplingimage.rememberSubSamplingImageState
import me.saket.telephoto.zoomable.OverzoomEffect
import me.saket.telephoto.zoomable.ZoomSpec
import me.saket.telephoto.zoomable.rememberZoomableState
import me.saket.telephoto.zoomable.zoomable
import okio.Path.Companion.toOkioPath

/** Separate window: dismissing this viewer never dismisses or edits the underlying draft. */
internal class ImagePreviewDialog(
    context: Context,
    name: String,
    remove: (() -> Unit)?,
    private val save: (() -> Unit)? = null,
    private val share: (() -> Unit)? = null,
    private val external: (() -> Unit)? = null,
) : ComponentDialog(context) {
    private var image by mutableStateOf<PreviewImage?>(null)
    private var failed by mutableStateOf(false)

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
                        ImagePreviewScreen(
                            name,
                            image,
                            ::dismiss,
                            remove?.let { action ->
                                {
                                    dismiss()
                                    action()
                                }
                            },
                            save,
                            share,
                            failed,
                            external,
                        )
                    }
                }
            }
        )
    }

    override fun show() {
        super.show()
        window?.apply {
            setBackgroundDrawableResource(android.R.color.transparent)
            setLayout(-1, -1)
        }
    }

    fun showImage(image: PreviewImage) {
        this.image?.close()
        this.image = image
    }

    fun showFailure() {
        failed = true
    }

    override fun dismiss() {
        super.dismiss()
        image?.close()
        image = null
    }
}

@Composable
internal fun ImagePreviewScreen(
    name: String,
    image: PreviewImage?,
    close: () -> Unit,
    remove: (() -> Unit)?,
    save: (() -> Unit)? = null,
    share: (() -> Unit)? = null,
    loadingFailed: Boolean = false,
    external: (() -> Unit)? = null,
) {
    Surface(color = Color(FactoryStyle.PANEL)) {
        Column(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    name,
                    Modifier.weight(1f),
                    color = Color(FactoryStyle.TEXT),
                    fontSize = 17.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (remove != null)
                    IconButton(onClick = remove) {
                        Icon(
                            painterResource(R.drawable.ic_trash),
                            stringResource(R.string.preview_remove, name),
                        )
                    }
                IconButton(onClick = close) {
                    Icon(painterResource(R.drawable.ic_x), stringResource(R.string.preview_close))
                }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (save != null)
                    TextButton(onClick = save) { Text(stringResource(R.string.preview_save)) }
                if (share != null)
                    TextButton(onClick = share) { Text(stringResource(R.string.preview_share)) }
                if (external != null)
                    TextButton(onClick = external) {
                        Text(stringResource(R.string.preview_external))
                    }
            }
            if (image == null) {
                Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                    if (loadingFailed)
                        Text(
                            stringResource(R.string.preview_failed),
                            color = Color(FactoryStyle.RED),
                        )
                    else
                        CircularProgressIndicator(
                            Modifier.size(32.dp),
                            color = Color(FactoryStyle.BLUE),
                        )
                }
            } else {
                OriginalImageViewer(image, name, Modifier.fillMaxWidth().weight(1f))
            }
        }
    }
}

@OptIn(me.saket.telephoto.ExperimentalTelephotoApi::class)
@Composable
private fun OriginalImageViewer(image: PreviewImage, name: String, modifier: Modifier) {
    val zoom =
        rememberZoomableState(
                zoomSpec = ZoomSpec(maxZoomFactor = 32f, overzoomEffect = OverzoomEffect.Disabled)
            )
            .apply { contentScale = ContentScale.Inside }
    val interactions = remember { MutableInteractionSource() }
    val pressed by interactions.collectIsPressedAsState()
    // Let gestures and flings run uninterrupted, then restore pixel alignment.
    LaunchedEffect(zoom, pressed, zoom.isAnimationRunning) {
        val transform = zoom.contentTransformation
        if (
            !pressed &&
                !zoom.isAnimationRunning &&
                transform.isSpecified &&
                transform.scale.scaleX == 1f
        ) {
            val delta = transform.offset.round().toOffset() - transform.offset
            if (delta != Offset.Zero) zoom.panBy(delta, SnapSpec())
        }
    }
    val scope = rememberCoroutineScope()
    var failed by remember(image) { mutableStateOf(false) }
    val source =
        remember(image) {
            SubSamplingImageSource.file(image.file.toOkioPath(), onClose = image.retain())
        }
    val state =
        rememberSubSamplingImageState(
            source,
            zoom,
            errorReporter =
                object : SubSamplingImageErrorReporter {
                    override fun onImageLoadingFailed(
                        e: java.io.IOException,
                        imageSource: SubSamplingImageSource,
                    ) {
                        failed = true
                    }
                },
        )
    Column(modifier) {
        Row {
            TextButton(
                enabled = state.imageSize != null,
                onClick = { scope.launch { zoom.resetZoom(SnapSpec()) } },
            ) {
                Text(stringResource(R.string.preview_fit))
            }
            TextButton(
                enabled = state.imageSize != null,
                onClick = {
                    scope.launch {
                        val size = state.imageSize ?: return@launch
                        zoom.resetZoom(SnapSpec())
                        zoom.zoomTo(1f, animationSpec = SnapSpec())
                        // Center in original pixels, not around the rounded fit image.
                        // Fractional offsets shrink tiles crossing zero on truncation.
                        val viewport = zoom.coordinateSystem.viewportSize
                        val origin =
                            Offset(
                                ((viewport.width.toInt() - size.width) / 2).toFloat(),
                                ((viewport.height.toInt() - size.height) / 2).toFloat(),
                            )
                        zoom.panBy(origin - zoom.contentTransformation.offset, SnapSpec())
                    }
                },
            ) {
                Text(stringResource(R.string.preview_actual))
            }
        }
        val description =
            stringResource(
                R.string.preview_zoom,
                (zoom.contentTransformation.scale.scaleX * 100).toInt(),
            )
        val position =
            stringResource(
                R.string.preview_position,
                zoom.contentTransformation.offset.x.toInt(),
                zoom.contentTransformation.offset.y.toInt(),
            )
        Box(
            Modifier.fillMaxWidth().weight(1f).clipToBounds(),
            contentAlignment = Alignment.Center,
        ) {
            // Telephoto keeps the fit bitmap behind pending region tiles. Keep the
            // decoder and gestures mounted, but never magnify that fallback.
            SubSamplingImage(
                state,
                stringResource(R.string.preview_image, name),
                Modifier.fillMaxSize()
                    .zoomable(zoom, interactionSource = interactions)
                    .drawWithContent { if (state.isImageDisplayedInFullQuality) drawContent() }
                    .semantics { stateDescription = "$description · $position" },
            )
            if (failed)
                Text(stringResource(R.string.preview_failed), color = Color(FactoryStyle.RED))
            else if (!state.isImageDisplayedInFullQuality)
                CircularProgressIndicator(Modifier.size(32.dp))
        }
    }
}
