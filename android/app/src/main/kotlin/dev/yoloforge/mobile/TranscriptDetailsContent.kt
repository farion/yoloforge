package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
internal fun TranscriptDetailText(text: String, color: Int) {
    SelectionContainer {
        Text(
            text,
            Modifier.padding(horizontal = 14.dp),
            color = Color(color),
            fontFamily = FontFamily.Monospace,
            fontSize = 14.sp,
        )
    }
}

@Composable
internal fun TranscriptDetailToggle(name: String, enabled: Boolean) {
    Row(
        Modifier.padding(horizontal = 14.dp).semantics {
            contentDescription = "$name: " + if (enabled) "Aktiviert" else "Deaktiviert"
        }
    ) {
        Text(
            "$name: ",
            color = Color(FactoryStyle.MUTED),
            fontFamily = FontFamily.Monospace,
            fontSize = 14.sp,
        )
        Icon(
            painterResource(if (enabled) R.drawable.ic_check_circle else R.drawable.ic_x),
            null,
            Modifier.size(18.dp),
            tint = Color(if (enabled) FactoryStyle.GREEN else FactoryStyle.MUTED),
        )
    }
}

@Composable
internal fun TranscriptDetailSpace() {
    val height = with(androidx.compose.ui.platform.LocalDensity.current) { 20.sp.toDp() }
    Spacer(Modifier.height(height))
}
