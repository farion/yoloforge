package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Bitmap
import android.view.Window
import androidx.activity.ComponentDialog
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Window boundary for the existing Activity; all preview controls render in Compose. */
internal class ImagePreviewDialog(
    context: Context, name: String, remove: Runnable?,
    private val save: (() -> Unit)? = null,
    private val share: (() -> Unit)? = null,
) : ComponentDialog(context) {
    private var bitmap by mutableStateOf<Bitmap?>(null)

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        setCanceledOnTouchOutside(false)
        setContentView(ComposeView(context).apply {
            setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
            setContent {
                YoloTheme {
                    ImagePreviewScreen(name, bitmap, ::dismiss, remove?.let { action ->
                        { dismiss(); action.run() }
                     }, save, share)
                }
            }
        })
    }

    override fun show() {
        super.show()
        window?.apply {
            setBackgroundDrawableResource(android.R.color.transparent)
            setLayout(-1, -1)
        }
    }

    fun showBitmap(bitmap: Bitmap) { this.bitmap = bitmap }
}

@Composable
internal fun ImagePreviewScreen(
    name: String,
    bitmap: Bitmap?,
    close: () -> Unit,
    remove: (() -> Unit)?,
    save: (() -> Unit)? = null,
    share: (() -> Unit)? = null,
) {
    Surface(color = Color(FactoryStyle.PANEL)) {
        Column(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    name, Modifier.weight(1f), color = Color(FactoryStyle.TEXT), fontSize = 17.sp,
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                if (remove != null) {
                    IconButton(onClick = remove) {
                        Icon(painterResource(R.drawable.ic_trash), "Bild entfernen: $name")
                    }
                }
                IconButton(onClick = close) {
                    Icon(painterResource(R.drawable.ic_x), "Bildvorschau schließen")
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (save != null) TextButton(onClick = save) { Text(stringResource(R.string.preview_save)) }
                if (share != null) TextButton(onClick = share) { Text(stringResource(R.string.preview_share)) }
            }
            if (bitmap == null) {
                Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(Modifier.size(32.dp), color = Color(FactoryStyle.BLUE))
                }
            } else {
                var transform by remember(bitmap) { mutableStateOf(PreviewTransform()) }
                Box(Modifier.fillMaxWidth().weight(1f).clipToBounds()
                    .pointerInput(bitmap) {
                        detectTransformGestures { centroid, movement, scale, _ ->
                            transform = transform.apply(scale, movement.x, movement.y,
                                centroid.x - size.width / 2f, centroid.y - size.height / 2f,
                                size.width.toFloat(), size.height.toFloat())
                        }
                    }) {
                    Image(bitmap.asImageBitmap(), "Bildvorschau: $name",
                        Modifier.fillMaxSize().semantics { stateDescription = "Zoom ${(transform.zoom * 100).toInt()}%" }
                        .graphicsLayer {
                            scaleX = transform.zoom; scaleY = transform.zoom
                            translationX = transform.x; translationY = transform.y
                        }, contentScale = ContentScale.Fit)
                }
            }
        }
    }
}
