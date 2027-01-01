package dev.yoloforge.mobile

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.yoloforge.mobile.resources.*
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

internal data class StatisticsTableRow(
    val section: String,
    val metric: String,
    val label: StringResource,
    val heading: Boolean = false,
    val help: StringResource = Res.string.statistics_missing,
)

internal val statisticsTableRows =
    listOf(
        StatisticsTableRow(
            "tokens",
            "total",
            Res.string.statistics_tokens,
            true,
            Res.string.statistics_token_help,
        ),
        StatisticsTableRow("tokens", "input", Res.string.statistics_input),
        StatisticsTableRow(
            "tokens",
            "output",
            Res.string.statistics_output,
            help = Res.string.statistics_output_help,
        ),
        StatisticsTableRow("tokens", "cache_read", Res.string.statistics_cache),
        StatisticsTableRow(
            "time",
            "",
            Res.string.statistics_time,
            true,
            Res.string.statistics_time_help,
        ),
        StatisticsTableRow(
            "time",
            "llm_sum_ms",
            Res.string.statistics_llm,
            help = Res.string.statistics_sum_help,
        ),
        StatisticsTableRow(
            "time",
            "tool_sum_ms",
            Res.string.statistics_tools,
            help = Res.string.statistics_sum_help,
        ),
        StatisticsTableRow(
            "time",
            "user_wait_ms",
            Res.string.statistics_user_wait,
            help = Res.string.statistics_user_wait_help,
        ),
        StatisticsTableRow(
            "time",
            "infrastructure_wait_ms",
            Res.string.statistics_infra_wait,
            help = Res.string.statistics_infra_wait_help,
        ),
        StatisticsTableRow(
            "files",
            "",
            Res.string.statistics_changes,
            true,
            Res.string.statistics_net_help,
        ),
        StatisticsTableRow(
            "files",
            "net_added",
            Res.string.statistics_added,
            help = Res.string.statistics_net_help,
        ),
        StatisticsTableRow(
            "files",
            "net_removed",
            Res.string.statistics_removed,
            help = Res.string.statistics_net_help,
        ),
        StatisticsTableRow(
            "tools",
            "calls",
            Res.string.statistics_calls,
            true,
            Res.string.statistics_calls_help,
        ),
        StatisticsTableRow("tools", "succeeded", Res.string.statistics_succeeded),
        StatisticsTableRow("tools", "failed", Res.string.statistics_failed),
        StatisticsTableRow("workflow", "", Res.string.statistics_workflow, true),
        StatisticsTableRow(
            "workflow",
            "implementation_rounds",
            Res.string.statistics_implementation,
            help = Res.string.statistics_implementation_help,
        ),
        StatisticsTableRow(
            "workflow",
            "review_steps",
            Res.string.statistics_reviews,
            help = Res.string.statistics_review_help,
        ),
        StatisticsTableRow("workflow", "", Res.string.statistics_prompts, true),
        StatisticsTableRow("workflow", "user_prompts", Res.string.statistics_user_prompts),
        StatisticsTableRow("workflow", "factory_prompts", Res.string.statistics_factory_prompts),
    )

@Composable
fun StatisticsScreen(result: StatisticsData?, failure: String?, loading: @Composable () -> Unit) {
    var explanation by remember { mutableStateOf<StatisticsTableRow?>(null) }
    val german = stringResource(Res.string.statistics_separator) == "."
    SelectionContainer {
        Column {
            failure?.let { Text(it, color = Color(FactoryColors.RED)) }
            if (result == null && failure == null) {
                Box(Modifier.fillMaxWidth().height(240.dp)) { loading() }
            }
            if (result != null) {
                for ((index, row) in statisticsTableRows.withIndex()) {
                    if (row.heading && index > 0)
                        HorizontalDivider(color = Color(FactoryColors.LINE))
                    val value =
                        if (row.metric.isNotEmpty())
                            result.formatted(row.section, row.metric, german)
                        else if (row.section == "time") "–" else ""
                    val weight = if (row.heading) FontWeight.Bold else FontWeight.Normal
                    Row(
                        Modifier.fillMaxWidth()
                            .clickable { explanation = row }
                            .padding(vertical = 3.dp)
                    ) {
                        Text(
                            stringResource(row.label),
                            Modifier.weight(1f)
                                .padding(start = if (row.heading) 0.dp else 12.dp, end = 8.dp),
                            color = Color(FactoryColors.TEXT),
                            fontSize = 14.sp,
                            fontWeight = weight,
                        )
                        Text(
                            value,
                            Modifier.weight(1f),
                            color =
                                Color(
                                    when (row.metric) {
                                        "net_added" -> FactoryColors.GREEN
                                        "net_removed" -> FactoryColors.RED
                                        else -> FactoryColors.TEXT
                                    }
                                ),
                            fontSize = 14.sp,
                            fontWeight = weight,
                            textAlign = TextAlign.End,
                        )
                    }
                }
            }
        }
    }
    explanation?.let { row ->
        AlertDialog(
            onDismissRequest = { explanation = null },
            title = { Text(stringResource(row.label)) },
            text = { Text(stringResource(row.help)) },
            confirmButton = {
                TextButton(onClick = { explanation = null }) {
                    Text(stringResource(Res.string.statistics_close))
                }
            },
        )
    }
}
