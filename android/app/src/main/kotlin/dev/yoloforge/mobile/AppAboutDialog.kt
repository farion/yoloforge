package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.widget.LinearLayout
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

internal fun MainActivity.drawerFooter(rows: LinearLayout) {
    rows.addView(View(this), LinearLayout.LayoutParams(1, 0, 1f))
    rows.addView(
        ComposeView(this).apply {
            setViewCompositionStrategy(
                ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
            )
            setContent {
                YoloTheme {
                    AppVersionFooter(BuildConfig.VERSION_NAME) {
                        closeFlyout()
                        AppAboutDialog(this@drawerFooter).show()
                    }
                }
            }
        },
        LinearLayout.LayoutParams(-1, -2),
    )
}

@Composable
internal fun AppVersionFooter(version: String, about: () -> Unit) {
    TextButton(onClick = about, modifier = Modifier.fillMaxWidth()) {
        Text("YoloForge App $version")
    }
}

internal class AppAboutDialog(context: Context) : OptionPickerDialog(context) {
    init {
        setTitle("About")
        val metrics = context.resources.displayMetrics
        content {
            AppAboutScreen(
                BuildConfig.VERSION_NAME,
                metrics.heightPixels * .8f / metrics.density,
                ::dismiss,
            )
        }
    }
}

@Composable
internal fun AppAboutScreen(version: String, maxHeight: Float, close: () -> Unit) {
    val uri = LocalUriHandler.current
    Surface(shape = MaterialTheme.shapes.extraLarge) {
        Column(Modifier.fillMaxWidth().heightIn(max = maxHeight.dp).padding(24.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "About",
                    Modifier.weight(1f).semantics { heading() },
                    style = MaterialTheme.typography.headlineSmall,
                )
                IconButton(onClick = close) {
                    Icon(painterResource(R.drawable.ic_x), "About schließen")
                }
            }
            Column(
                Modifier.weight(1f, fill = false)
                    .verticalScroll(rememberScrollState())
                    .padding(top = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("YoloForge", style = MaterialTheme.typography.titleLarge)
                Text("v$version")
                Text("License GPL v3.0")
                TextButton(onClick = { uri.openUri("https://github.com/farion/yoloforge") }) {
                    Text("GitHub")
                }
            }
        }
    }
}
