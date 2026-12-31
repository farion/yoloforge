package dev.yoloforge.mobile

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

@Composable
internal fun ReleaseFormScreen(form: ReleaseFormState) {
    Column(Modifier.fillMaxWidth()) {
        if (form.runnerSelection)
            ReleaseChoice(
                "Release-Runner",
                form.runners.map { it.optString("name") },
                form.runnerIndex,
                { form.runnerIndex = it },
            )
        for (field in form.attributes) {
            val key = field.optString("key")
            val title = field.optString("label", key)
            when (field.optString("kind")) {
                "checkbox" -> {
                    if (field.optBoolean("required") || field.opt("default") is Boolean)
                        Row {
                            Checkbox(
                                checked = form.choices[key] == true,
                                onCheckedChange = { form.choices[key] = it },
                                modifier = Modifier.semantics { contentDescription = title },
                            )
                            Text(title, color = Color(FactoryStyle.TEXT))
                        }
                    else
                        ReleaseChoice(
                            title,
                            listOf("Nicht gesetzt", "Ja", "Nein"),
                            when (form.choices[key]) {
                                true -> 1
                                false -> 2
                                else -> 0
                            },
                            {
                                form.choices[key] =
                                    when (it) {
                                        1 -> true
                                        2 -> false
                                        else -> JSONObject.NULL
                                    }
                            },
                        )
                }
                "choice" -> {
                    val choices = listOf("Bitte auswählen") + ReleaseFormState.options(field)
                    ReleaseChoice(
                        title,
                        choices,
                        choices.indexOf(form.choices[key]).coerceAtLeast(0),
                        { form.choices[key] = if (it == 0) JSONObject.NULL else choices[it] },
                    )
                }
                else -> {
                    Text(title, color = Color(FactoryStyle.TEXT))
                    BasicTextField(
                        state = requireNotNull(form.text[key]),
                        lineLimits = TextFieldLineLimits.SingleLine,
                        keyboardOptions =
                            KeyboardOptions(
                                keyboardType =
                                    if (field.optString("kind") == "number") KeyboardType.Ascii
                                    else KeyboardType.Text
                            ),
                        modifier =
                            Modifier.fillMaxWidth()
                                .heightIn(min = 44.dp)
                                .border(1.dp, Color(FactoryStyle.LINE), RoundedCornerShape(8.dp))
                                .padding(horizontal = 13.dp, vertical = 11.dp)
                                .semantics { contentDescription = title },
                        textStyle = TextStyle(color = Color(FactoryStyle.TEXT), fontSize = 15.sp),
                    )
                }
            }
            form.errors[key]?.let { Text(it, color = Color(FactoryStyle.RED)) }
        }
    }
}

@Composable
internal fun ReleaseChoice(
    title: String,
    choices: List<String>,
    index: Int,
    select: (Int) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    Column {
        TextButton(
            onClick = { expanded = true },
            modifier = Modifier.semantics { contentDescription = title },
        ) {
            Text("$title: ${choices.getOrNull(index).orEmpty()}")
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            for ((position, label) in choices.withIndex()) DropdownMenuItem(
                text = { Text(label) },
                onClick = {
                    expanded = false
                    select(position)
                },
            )
        }
    }
}
