package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun StatisticsScreen(
    result: StatisticsData?,
    failure: String?,
    expanded: Set<String>,
    collapseLabel: String,
    expandLabel: String,
    details: @Composable (String) -> String,
    loading: @Composable () -> Unit,
    toggle: (String) -> Unit,
) {
    SelectionContainer {
        Column {
            Text(
                "Nur gemessene Werte. Fehlende Messwerte sind keine Nullwerte.",
                color = Color(FactoryColors.TEXT),
            )
            Text(
                "Beobachtete Anfragedauer ist keine Modellrechenzeit. Gemeldete Kosten sind keine Rechnung.",
                color = Color(FactoryColors.TEXT),
            )
            failure?.let { Text(it, color = Color(FactoryColors.RED)) }
            if (result == null && failure == null) {
                Box(Modifier.fillMaxWidth().height(240.dp)) { loading() }
            }
            if (result != null)
                for (section in StatisticsData.sections) {
                    val key = section.key
                    Text(
                        section.title,
                        Modifier.padding(top = 16.dp, bottom = 8.dp),
                        color = Color(FactoryColors.TEXT),
                        fontSize = 17.sp,
                    )
                    val summary = section.metrics.first()
                    Metric(summary, result.value(key, summary))
                    val open = key in expanded
                    val description = details(section.title)
                    DisableSelection {
                        TextButton(
                            onClick = { toggle(key) },
                            modifier = Modifier.semantics { contentDescription = description },
                        ) {
                            Text(if (open) collapseLabel else expandLabel)
                        }
                    }
                    if (open) {
                        for (metric in section.metrics.drop(1)) Metric(
                            metric,
                            result.value(key, metric),
                        )
                        for (group in result.groups(key)) {
                            Text(
                                group.dimension,
                                color = Color(FactoryColors.TEXT),
                                fontSize = 12.sp,
                            )
                            Metric(group.metric, group.value)
                        }
                    }
                }
        }
    }
}

@Composable
private fun Metric(metric: String, value: String) {
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Text(
            StatisticsData.label(metric),
            Modifier.weight(1f),
            color = Color(FactoryColors.TEXT),
            fontSize = 14.sp,
        )
        Text(value, color = Color(FactoryColors.TEXT), fontSize = 14.sp)
    }
}
