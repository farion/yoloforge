package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Bitmap
import android.view.Window
import androidx.activity.ComponentDialog
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Window boundary for the existing Activity; all preview controls render in Compose. */
internal class ImagePreviewDialog(context: Context, name: String, remove: Runnable?) : ComponentDialog(context) {
    private var bitmap by mutableStateOf<Bitmap?>(null)

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        val metrics = context.resources.displayMetrics
        val previewHeight = (metrics.heightPixels * .63f / metrics.density).dp
        setContentView(ComposeView(context).apply {
            setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
            setContent {
                YoloTheme {
                    ImagePreviewScreen(name, bitmap, previewHeight, ::dismiss, remove?.let { action ->
                        { dismiss(); action.run() }
                    })
                }
            }
        })
    }

    override fun show() {
        super.show()
        val metrics = context.resources.displayMetrics
        window?.apply {
            setBackgroundDrawableResource(android.R.color.transparent)
            setLayout(
                minOf(metrics.widthPixels - FactoryStyle.dp(context, 32), FactoryStyle.dp(context, 860)),
                android.view.ViewGroup.LayoutParams.WRAP_CONTENT,
            )
        }
    }

    fun showBitmap(bitmap: Bitmap) { this.bitmap = bitmap }
}

@Composable
internal fun ImagePreviewScreen(
    name: String,
    bitmap: Bitmap?,
    previewHeight: Dp,
    close: () -> Unit,
    remove: (() -> Unit)?,
) {
    Surface(color = Color(FactoryStyle.PANEL), shape = RoundedCornerShape(8.dp)) {
        Column(Modifier.fillMaxWidth().padding(start = 16.dp, top = 12.dp, end = 16.dp, bottom = 16.dp)) {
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
            if (bitmap == null) {
                Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(Modifier.size(32.dp), color = Color(FactoryStyle.BLUE))
                }
            } else {
                Image(
                    bitmap.asImageBitmap(), "Bildvorschau: $name",
                    Modifier.fillMaxWidth().height(previewHeight), contentScale = ContentScale.Fit,
                )
            }
        }
    }
}
