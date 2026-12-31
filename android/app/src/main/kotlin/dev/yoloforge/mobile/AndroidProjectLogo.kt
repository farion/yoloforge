package dev.yoloforge.mobile

import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.Dp

@Composable
internal fun ProjectLogoScreen(bitmap: Bitmap?, name: String, side: Dp) {
    ProjectLogoScreen(bitmap?.asImageBitmap(), name, side)
}
