package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
internal fun IntentPromptScreen(content: IntentPromptContent) {
    IntentPromptScreen(content) { TranscriptRichText(it) }
}

@Composable
internal fun IntentHistoryScreen(
    state: IntentDetailHistory,
    rows: List<IntentHistoryRow>,
    load: () -> Unit,
) {
    IntentHistoryScreen(state, rows, load, FactoryStyle.FACTORY_BACKGROUND) { color ->
        Icon(
            painterResource(R.drawable.ic_factory),
            "Factory",
            Modifier.padding(end = 8.dp).size(14.dp),
            tint = Color(color),
        )
    }
}

@Composable
internal fun ConversationIdentityScreen(title: String, status: String, color: Int) {
    Column {
        Text(
            title,
            color = Color(FactoryStyle.TEXT),
            fontSize = 17.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        ComposeStatusPill(status, color, Modifier.padding(top = 8.dp, bottom = 6.dp))
    }
}

@Composable
internal fun FactoryAgentNoticeScreen(text: String) {
    Text(
        text,
        Modifier.fillMaxWidth()
            .background(Color(FactoryStyle.PANEL))
            .padding(horizontal = 13.dp, vertical = 11.dp),
        color = Color(FactoryStyle.MUTED),
        fontSize = 14.sp,
    )
}
