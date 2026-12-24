package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.ui.Alignment
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.platform.testTag

/** Header placement host; the title, tooltip and accessibility heading are Compose. */
internal class HeaderTitleView(context: Context) : AbstractComposeView(context) {
    private var title by mutableStateOf("")
    private var tooltip by mutableStateOf<String?>(null)
    private var navigation by mutableStateOf<IntentHeaderNavigation?>(null)
    init { setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool) }
    fun show(title: String, tooltip: String? = title) { this.title = title; this.tooltip = tooltip }
    fun textBlocks() = listOf(title)
    fun intentNavigation(status: PhaseStatusState, jump: () -> Unit, current: () -> Unit) {
        navigation = IntentHeaderNavigation(status, jump, current)
    }
    @Composable override fun Content() { YoloTheme {
        val nav = navigation
        if (nav == null) HeaderTitleScreen(title, tooltip)
        else IntentHeaderTitleScreen(title, tooltip, nav.status.value, nav.jump, nav.current)
    } }
}

@Composable
internal fun IntentHeaderTitleScreen(title: String, tooltip: String?, pill: PhasePill, jump: () -> Unit, current: () -> Unit) {
    BoxWithConstraints {
        val statusWidth = (maxWidth - 112.dp).coerceIn(28.dp, 130.dp)
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f).testTag("intent-header-title")) { HeaderTitleScreen(title, tooltip) }
            if (pill.visible) ComposeStatusPill(pill.text, intentWaitColor(pill.intentState, pill.stateSince, pill.color),
                Modifier.widthIn(max = statusWidth).testTag("intent-header-status"), icon = pill.icon)
            for ((icon, label, action) in listOf(
                Triple(R.drawable.ic_list_checks, R.string.intent_jump_section, jump),
                Triple(R.drawable.ic_caret_down, R.string.intent_current_step, current))) {
                val description = stringResource(label)
                ActionHelp(description, null) {
                    IconButton(onClick = action, modifier = Modifier.size(40.dp).testTag("intent-header-action/$label")) {
                        Icon(painterResource(icon), description, tint = Color(FactoryStyle.TEXT))
                    }
                }
            }
        }
    }
}

private data class IntentHeaderNavigation(val status: PhaseStatusState, val jump: () -> Unit, val current: () -> Unit)

@Composable
internal fun HeaderTitleScreen(title: String, tooltip: String? = title) {
    val text: @Composable () -> Unit = {
        Text(title, Modifier.semantics { heading() }, color = Color(FactoryStyle.TEXT),
            fontSize = 19.sp, lineHeight = 23.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    if (tooltip == null) text() else ActionHelp(tooltip, null, content = text)
}
