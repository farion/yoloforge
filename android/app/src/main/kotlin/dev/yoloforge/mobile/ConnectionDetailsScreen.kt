package dev.yoloforge.mobile

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** Pure cached-data view. No request, storage read or refresh effect belongs here. */
@Composable
internal fun ConnectionDetailsScreen(state: ConnectionUiState) {
    Surface { ConnectionDetailsContent(state) }
}

@Composable
private fun ConnectionDetailsContent(state: ConnectionUiState) {
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().padding(top = 10.dp, bottom = 16.dp),
            verticalAlignment = Alignment.Top,
        ) {
            ConnectionNode(
                R.drawable.ic_device_mobile,
                "Dieses Gerät",
                "Bereit",
                Color(FactoryStyle.GREEN),
                Modifier.weight(1f),
            )
            Box(
                Modifier.padding(top = 9.dp).size(48.dp, 42.dp),
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier.fillMaxWidth()
                        .height(2.dp)
                        .background(Color(if (state.active) state.color else FactoryStyle.LINE))
                )
                if (state.internet) {
                    Icon(
                        painterResource(R.drawable.ic_globe),
                        "Verbindung übers Internet",
                        Modifier.size(24.dp).background(MaterialTheme.colorScheme.surface),
                        tint = Color(FactoryStyle.BLUE),
                    )
                }
            }
            ConnectionNode(
                R.drawable.ic_hard_drives,
                "Factory-Server",
                state.caption,
                Color(state.color),
                Modifier.weight(1f),
            )
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outline)
        ConnectionField("Server", state.endpoint)
        ConnectionField(
            "Serverversion",
            state.serverVersion.ifEmpty { stringResource(R.string.value_unknown) },
        )
        ConnectionField(
            "Offene Zustellungen",
            state.pendingCount?.let { stringResource(R.string.count_value, it) }
                ?: stringResource(R.string.value_unknown),
        )
        state.role?.let { ConnectionField("Zugriff", it) }
    }
}

@Composable
private fun ConnectionNode(
    @DrawableRes icon: Int,
    title: String,
    status: String,
    color: Color,
    modifier: Modifier,
) {
    Column(
        modifier,
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Icon(painterResource(icon), null, Modifier.size(42.dp), tint = color)
        Text(title, textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyMedium)
        Text(
            status,
            color = color,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

@Composable
private fun ConnectionField(caption: String, value: String) {
    Column(Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
        Text(
            caption,
            Modifier.semantics { heading() },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelMedium,
        )
        SelectionContainer { Text(value, style = MaterialTheme.typography.bodyLarge) }
    }
}
