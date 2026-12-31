package dev.yoloforge.mobile

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

@Composable
fun CollectionAction(label: String, action: () -> Unit) {
    Button(onClick = action, shape = FactoryControlShape, modifier = Modifier.fillMaxWidth()) {
        Text(label)
    }
}
