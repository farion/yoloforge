package dev.yoloforge.mobile

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale

internal fun projectInitial(name: String): String =
    name.trim().let {
        if (it.isEmpty()) "?"
        else String(Character.toChars(it.codePointAt(0))).uppercase(Locale.ROOT)
    }

@Composable
internal fun ProjectLogoScreen(bitmap: Bitmap?, name: String, side: Dp) {
    val description = "Projektlogo: $name"
    if (bitmap != null) {
        Image(bitmap.asImageBitmap(), description, Modifier.size(side))
    } else {
        Box(
            Modifier.size(side)
                .background(Color(FactoryStyle.LINE), RoundedCornerShape(4.dp))
                .semantics { contentDescription = description },
            contentAlignment = Alignment.Center,
        ) {
            Text(projectInitial(name), color = Color.White, fontSize = (side.value * 0.75f).sp)
        }
    }
}
