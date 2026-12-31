package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.sp

internal class TranscriptActionView(
    context: Context,
    private val title: String,
    private val action: (() -> Unit)?,
    private val consumeOnOpen: Boolean = true,
    private val created: Boolean = false,
) : AbstractComposeView(context) {
    constructor(context: Context) : this(context, "", null)

    private val claim = TranscriptActionClaim(action == null)
    private var executed by mutableStateOf(claim.executed)

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun text(): String =
        if (executed) context.getString(R.string.direct_action_executed, title) else title

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> = buildList {
        if (created)
            add(
                OpenCodeTranscript.PreviewLine(
                    context.getString(R.string.follow_up_created),
                    FactoryStyle.GREEN,
                    false,
                )
            )
        add(
            OpenCodeTranscript.PreviewLine(
                text(),
                if (executed) FactoryStyle.MUTED else FactoryStyle.BLUE,
                false,
            )
        )
    }

    private fun activate() {
        if (consumeOnOpen) {
            if (!claim.claim()) return
            executed = true
        }
        action?.invoke()
    }

    @Composable
    override fun Content() {
        YoloTheme {
            androidx.compose.foundation.layout.Column {
                if (created)
                    Text(
                        context.getString(R.string.follow_up_created),
                        color = Color(FactoryStyle.GREEN),
                    )
                TranscriptActionScreen(text(), executed, ::activate)
            }
        }
    }
}

@Composable
internal fun TranscriptActionScreen(text: String, executed: Boolean, activate: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Text(
        text,
        if (executed) Modifier
        else
            Modifier.clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = activate,
            ),
        color = Color(if (executed) FactoryStyle.MUTED else FactoryStyle.BLUE),
        style =
            TextStyle(
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
                platformStyle = PlatformTextStyle(includeFontPadding = false),
                textDecoration = if (executed) TextDecoration.None else TextDecoration.Underline,
            ),
    )
}
