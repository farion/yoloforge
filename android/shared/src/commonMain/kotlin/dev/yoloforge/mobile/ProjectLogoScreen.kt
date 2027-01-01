package dev.yoloforge.mobile

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

fun projectInitial(name: String): String {
    val trimmed = name.trim()
    if (trimmed.isEmpty()) return "?"
    val pair = trimmed.first().isHighSurrogate() && trimmed.getOrNull(1)?.isLowSurrogate() == true
    return trimmed.take(if (pair) 2 else 1).uppercase()
}

@Composable
fun ProjectLogoScreen(bitmap: ImageBitmap?, name: String, side: Dp) {
    val description = "Projektlogo: $name"
    if (bitmap != null) {
        Image(bitmap, description, Modifier.size(side).clip(RoundedCornerShape(4.dp)))
    } else {
        Box(
            Modifier.size(side)
                .background(Color(FactoryColors.LINE), RoundedCornerShape(4.dp))
                .semantics { contentDescription = description },
            contentAlignment = Alignment.Center,
        ) {
            Text(projectInitial(name), color = Color.White, fontSize = (side.value * 0.75f).sp)
        }
    }
}
