package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

@Composable
fun ChoicePickerScreen(
    title: String,
    description: String?,
    labels: List<String>,
    selected: Int,
    immediate: Boolean,
    maxHeight: Float,
    select: (Int) -> Unit,
    cancel: () -> Unit,
    save: () -> Unit,
    cancelLabel: String = "Abbrechen",
) {
    val list =
        rememberLazyListState(
            initialFirstVisibleItemIndex = if (selected in labels.indices) selected else 0
        )
    PickerFrame(
        title,
        description,
        maxHeight,
        {
            LazyColumn(
                Modifier.weight(1f, fill = false)
                    .fillMaxWidth()
                    .padding(top = 12.dp)
                    .selectableGroup(),
                state = list,
            ) {
                itemsIndexed(labels) { index, label ->
                    Row(
                        Modifier.fillMaxWidth()
                            .heightIn(min = 48.dp)
                            .selectable(
                                selected == index,
                                role = Role.RadioButton,
                                onClick = { select(index) },
                            ),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(selected == index, onClick = null)
                        Text(label, Modifier.padding(start = 12.dp, top = 8.dp, bottom = 8.dp))
                    }
                }
            }
        },
        {
            PickerButtons(
                cancel,
                if (immediate) null else save,
                selected in labels.indices,
                cancelLabel,
            )
        },
    )
}
