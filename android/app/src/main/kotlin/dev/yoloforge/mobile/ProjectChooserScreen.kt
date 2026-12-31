package dev.yoloforge.mobile

import android.animation.ValueAnimator
import android.graphics.Bitmap
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.yoloforge.mobile.IntentFlow.OverviewAttention
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal data class ProjectChoice(
    val id: String,
    val name: String,
    val logo: Bitmap? = null,
    val attention: OverviewAttention? = null,
    val loadLogo: (() -> Bitmap?)? = null,
)

/** Recomposition and popup dismissal are read-only; only an option click selects a project. */
@Composable
internal fun ProjectChooserScreen(
    options: List<ProjectChoice>,
    selectedId: String?,
    beforeOpen: () -> Boolean,
    select: (String) -> Unit,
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
                ProjectChoiceLabel(selected, Modifier.weight(1f))
                Icon(
                    painterResource(R.drawable.ic_caret_down),
                    null,
                    Modifier.size(18.dp),
                    tint = Color(FactoryStyle.TEXT),
                )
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
                text = { ProjectChoiceLabel(option, Modifier.fillMaxWidth()) },
                trailingIcon = { option.attention?.let { ProjectAttention(it) } },
                onClick = {
                    expanded = false
                    select(option.id)
                },
            )
        }
    }
}

@Composable
private fun ProjectChoiceLabel(choice: ProjectChoice?, modifier: Modifier) {
    val name = choice?.name ?: "Projekt auswählen"
    val logo by
        produceState(choice?.logo, choice?.id, choice?.logo) {
            if (value == null) value = withContext(Dispatchers.IO) { choice?.loadLogo?.invoke() }
        }
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.padding(end = 8.dp).size(24.dp)) {
            ProjectLogoScreen(logo, choice?.name.orEmpty(), 24.dp)
        }
        Text(
            name,
            Modifier.weight(1f).testTag("project-label-${choice?.id.orEmpty()}"),
            color = Color(FactoryStyle.TEXT),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
@OptIn(ExperimentalMaterial3Api::class)
private fun ProjectAttention(attention: OverviewAttention) {
    val animate =
        remember { ValueAnimator.areAnimatorsEnabled() } &&
            (attention == OverviewAttention.WORKING ||
                attention == OverviewAttention.WAITING ||
                attention == OverviewAttention.WAITING_NORMAL)
    val rotation =
        if (animate) {
            val angle by
                rememberInfiniteTransition(label = "Project activity")
                    .animateFloat(
                        0f,
                        360f,
                        infiniteRepeatable(tween(2400, easing = LinearEasing)),
                        label = "Project activity rotation",
                    )
            angle
        } else 0f
    TooltipBox(
        positionProvider =
            TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = { PlainTooltip { Text(attention.hint) } },
        state = rememberTooltipState(),
    ) {
        Icon(
            painterResource(attention.icon()),
            attention.hint,
            Modifier.size(18.dp).rotate(rotation),
            tint = Color(attention.color),
        )
    }
}
