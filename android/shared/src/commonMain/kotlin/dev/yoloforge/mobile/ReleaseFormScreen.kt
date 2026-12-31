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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun ReleaseFormScreen(form: ReleaseFormState) {
    Column(Modifier.fillMaxWidth()) {
        if (form.runnerSelection)
            ReleaseChoice(
                "Release-Runner",
                form.runners.map { it.name },
                form.runnerIndex,
                { form.runnerIndex = it },
            )
        for (field in form.attributes) {
            val key = field.key
            val title = field.label
            when (field.kind) {
                ReleaseKind.CHECKBOX -> {
                    if (field.binary)
                        Row {
                            Checkbox(
                                checked = form.checks[key] == true,
                                onCheckedChange = { form.checks[key] = it },
                                modifier = Modifier.semantics { contentDescription = title },
                            )
                            Text(title, color = Color(FactoryColors.TEXT))
                        }
                    else
                        ReleaseChoice(
                            title,
                            listOf("Nicht gesetzt", "Ja", "Nein"),
                            when (form.checks[key]) {
                                true -> 1
                                false -> 2
                                else -> 0
                            },
                            {
                                form.checks[key] =
                                    when (it) {
                                        1 -> true
                                        2 -> false
                                        else -> null
                                    }
                            },
                        )
                }
                ReleaseKind.CHOICE -> {
                    ReleaseChoice(
                        title,
                        listOf("Bitte auswählen") + field.options,
                        field.options.indexOf(form.choices[key]) + 1,
                        { form.choices[key] = field.options.getOrNull(it - 1) },
                    )
                }
                else -> {
                    Text(title, color = Color(FactoryColors.TEXT))
                    BasicTextField(
                        state = requireNotNull(form.text[key]),
                        lineLimits = TextFieldLineLimits.SingleLine,
                        keyboardOptions =
                            KeyboardOptions(
                                keyboardType =
                                    if (field.kind == ReleaseKind.NUMBER) KeyboardType.Ascii
                                    else KeyboardType.Text
                            ),
                        modifier =
                            Modifier.fillMaxWidth()
                                .heightIn(min = 44.dp)
                                .border(1.dp, Color(FactoryColors.LINE), RoundedCornerShape(8.dp))
                                .padding(horizontal = 13.dp, vertical = 11.dp)
                                .semantics { contentDescription = title },
                        textStyle = TextStyle(color = Color(FactoryColors.TEXT), fontSize = 15.sp),
                    )
                }
            }
            form.errors[key]?.let { Text(it, color = Color(FactoryColors.RED)) }
        }
    }
}

@Composable
private fun ReleaseChoice(title: String, choices: List<String>, index: Int, select: (Int) -> Unit) =
    FormDropdown(title, choices, "$title: ${choices.getOrNull(index).orEmpty()}", Modifier, select)
