package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp

/** Mounting boundary; action availability is checked again at invocation time. */
internal class ConversationActionView
@JvmOverloads
constructor(context: Context, private val link: Boolean = false) : AbstractComposeView(context) {
    private var title by mutableStateOf("")
    private var blocked by mutableStateOf<String?>(null)
    private var running by mutableStateOf(false)
    private var action: (() -> Unit)? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(title: String, blocked: String?, action: () -> Unit, running: Boolean = false) {
        this.title = title
        this.blocked = blocked
        this.action = action
        this.running = running
    }

    fun textBlocks() = listOf(title)

    @Composable
    override fun Content() {
        YoloTheme {
            ConversationActionScreen(title, blocked, link, running) {
                if (blocked == null) action?.invoke()
            }
        }
    }
}

@Composable
internal fun ConversationActionScreen(
    title: String,
    blocked: String?,
    link: Boolean,
    running: Boolean = false,
    action: () -> Unit,
) {
    ActionHelp(title, blocked) {
        val modifier =
            Modifier.fillMaxWidth().heightIn(min = 44.dp).semantics {
                contentDescription = title
                stateDescription = blocked.orEmpty()
            }
        if (link)
            TextButton(
                onClick = action,
                enabled = blocked == null,
                modifier = modifier,
                contentPadding = PaddingValues(0.dp),
            ) {
                Row(Modifier.fillMaxWidth()) {
                    if (running) TranscriptDisclosureActivity()
                    Text(
                        title,
                        color =
                            Color(if (blocked == null) FactoryStyle.BLUE else FactoryStyle.MUTED),
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
        else
            Button(
                onClick = action,
                shape = FactoryControlShape,
                enabled = blocked == null,
                modifier = modifier,
            ) {
                if (running)
                    CircularProgressIndicator(
                        Modifier.padding(end = 6.dp).size(18.dp),
                        strokeWidth = 2.dp,
                    )
                Text(title)
            }
    }
}
