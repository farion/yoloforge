package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Actions are tool activity, not Factory prompts; receipts are quiet trailing metadata. */
internal class IntentHistoryActivityView(
    context: Context,
    private val text: String,
    private val receipt: Boolean = false,
    private val color: Int = if (receipt) FactoryStyle.MUTED else FactoryStyle.PETROL,
    private val orderHeader: Boolean = false,
    private val open: (() -> Unit)? = null,
) : AbstractComposeView(context) {
    constructor(context: Context) : this(context, "")

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        YoloTheme {
            val textStyle =
                TextStyle(
                    fontFamily = FontFamily.Monospace,
                    fontSize = 14.sp,
                    platformStyle = PlatformTextStyle(includeFontPadding = false),
                )
            Column {
                Row(Modifier.fillMaxWidth()) {
                    if (!receipt) {
                        val userIcon = orderHeader || color == FactoryStyle.PURPLE
                        Icon(
                            painterResource(
                                if (userIcon) R.drawable.ic_user else R.drawable.ic_factory
                            ),
                            if (orderHeader) context.getString(R.string.intent_history_order)
                            else if (userIcon) context.getString(R.string.user_action_required)
                            else "Factory",
                            Modifier.padding(end = 8.dp).size(14.dp),
                            tint = Color(color),
                        )
                    }
                    if (open != null) {
                        Text(
                            text,
                            Modifier.weight(1f)
                                .clickable(
                                    onClickLabel = context.getString(R.string.review_open_answer),
                                    role = Role.Button,
                                    onClick = open,
                                ),
                            color = Color(color),
                            style = textStyle.copy(textDecoration = TextDecoration.Underline),
                        )
                    } else
                        SelectionContainer(Modifier.weight(1f)) {
                            Text(
                                text,
                                Modifier.fillMaxWidth(),
                                color = Color(color),
                                textAlign = if (receipt) TextAlign.End else TextAlign.Start,
                                style = textStyle,
                            )
                        }
                }
                if (orderHeader) Text("", style = textStyle)
            }
        }
    }
}
