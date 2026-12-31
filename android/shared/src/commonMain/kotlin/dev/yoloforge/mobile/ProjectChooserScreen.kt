package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

interface ProjectOption {
    val id: String
    val name: String
}

/** Recomposition and popup dismissal are read-only; only an option click selects a project. */
@Composable
fun <T : ProjectOption> ProjectChooserScreen(
    options: List<T>,
    selectedId: String?,
    beforeOpen: () -> Boolean,
    select: (String) -> Unit,
    caret: Painter,
    logo: @Composable (T?) -> ImageBitmap?,
    attention: @Composable (T) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    val selected = options.firstOrNull { it.id == selectedId }
    val reason = if (options.isEmpty()) "Es sind keine Projekte vorhanden." else null
    val windowWidth = LocalWindowInfo.current.containerSize.width
    val menuWidth =
        (with(LocalDensity.current) { windowWidth.toDp() } - 32.dp).coerceIn(1.dp, 360.dp)
    Box(Modifier.fillMaxWidth()) {
        ActionHelp("Projekt auswählen", reason) {
            TextButton(
                onClick = { if (beforeOpen()) expanded = true },
                enabled = reason == null,
                modifier =
                    Modifier.fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .testTag("project-chooser")
                        .semantics { contentDescription = "Projekt auswählen" },
            ) {
                ProjectChoiceLabel(selected, logo(selected), Modifier.weight(1f))
                Icon(caret, null, Modifier.size(18.dp), tint = Color(FactoryColors.TEXT))
            }
        }
        DropdownMenu(
            expanded = expanded,
            onDismissRequest = { expanded = false },
            modifier = Modifier.width(menuWidth).testTag("project-options"),
        ) {
            if (selected == null)
                DropdownMenuItem(
                    modifier = Modifier.testTag("project-placeholder"),
                    text = { Text("Projekt auswählen") },
                    enabled = false,
                    onClick = {},
                )
            for (option in options) DropdownMenuItem(
                modifier = Modifier.testTag("project-option-${option.id}"),
                text = { ProjectChoiceLabel(option, logo(option), Modifier.fillMaxWidth()) },
                trailingIcon = { attention(option) },
                onClick = {
                    expanded = false
                    select(option.id)
                },
            )
        }
    }
}

@Composable
private fun ProjectChoiceLabel(choice: ProjectOption?, logo: ImageBitmap?, modifier: Modifier) {
    val name = choice?.name ?: "Projekt auswählen"
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.padding(end = 8.dp).size(24.dp)) {
            ProjectLogoScreen(logo, choice?.name.orEmpty(), 24.dp)
        }
        Text(
            name,
            Modifier.weight(1f).testTag("project-label-${choice?.id.orEmpty()}"),
            color = Color(FactoryColors.TEXT),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun ProjectAttention(icon: Painter, hint: String, color: Int, rotation: Float) {
    ActionHelp(hint, null) {
        Icon(icon, hint, Modifier.size(18.dp).rotate(rotation), tint = Color(color))
    }
}
