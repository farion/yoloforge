package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Neutral run boundary; state changes remain separate chronological entries. */
internal class IntentHistorySectionView(
    context: Context,
    private val label: String,
    private val time: String,
) : AbstractComposeView(context) {
    constructor(context: Context) : this(context, "", "")

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @androidx.compose.runtime.Composable
    override fun Content() {
        YoloTheme {
            val style =
                TextStyle(
                    fontFamily = FontFamily.Monospace,
                    fontSize = 14.sp,
                    platformStyle = PlatformTextStyle(includeFontPadding = false),
                )
            Column(
                Modifier.fillMaxWidth().padding(top = 10.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    HorizontalDivider(
                        Modifier.weight(1f).testTag("intent-section-divider-left"),
                        color = Color(FactoryStyle.LINE),
                    )
                    SelectionContainer(Modifier.weight(4f).padding(horizontal = 8.dp)) {
                        Text(
                            label,
                            Modifier.fillMaxWidth(),
                            color = Color(FactoryStyle.TEXT),
                            textAlign = TextAlign.Center,
                            style = style.copy(fontWeight = FontWeight.Bold),
                        )
                    }
                    HorizontalDivider(
                        Modifier.weight(1f).testTag("intent-section-divider-right"),
                        color = Color(FactoryStyle.LINE),
                    )
                }
                SelectionContainer {
                    Text(
                        time,
                        Modifier.fillMaxWidth(),
                        color = Color(FactoryStyle.MUTED),
                        textAlign = TextAlign.Center,
                        style = style,
                    )
                }
            }
        }
    }
}
