package dev.yoloforge.mobile

abstract class QuestionReply<out C : QuestionChoice>(val choices: List<C>) {
    abstract fun version(): String

    var index = 0

    fun multi(): Boolean = choices.size > 1

    fun review(): Boolean = index == choices.size

    fun active(): C? = choices.getOrNull(index)

    fun ready(): Boolean = choices.all { it.valid() || multi() && !it.required() && !it.started() }

    fun restoreTab(saved: Int?, previous: Int?, open: Boolean) {
        index =
            when {
                saved != null -> saved.coerceIn(0, choices.size)
                multi() && !open -> choices.size
                else -> previous?.coerceIn(0, choices.size) ?: 0
            }
    }

    fun selectTab(target: Int, beforeChange: () -> Unit): Boolean {
        if (target !in 0..choices.size || target == index) return false
        beforeChange()
        index = target
        return true
    }

    fun selectOption(value: String, custom: Boolean, locked: Boolean, flush: () -> Unit): Boolean {
        if (locked) return false
        val choice = active() ?: return false
        flush()
        if (custom) choice.own = !choice.multiple || !choice.own else choice.select(value)
        return true
    }
}

open class QuestionChoice(
    val title: String,
    val heading: String,
    val options: List<Option>,
    val multiple: Boolean,
    val custom: Boolean,
    private val required: Boolean,
    protected open val minimum: Long = 0,
    protected open val maximum: Long = Long.MAX_VALUE,
) {
    data class Option(val value: String, val label: String, val display: String = label)

    val selected = linkedSetOf<String>()
    var own = false
    var text = ""

    fun required(): Boolean = required

    fun editable(): Boolean = own || !multiple && options.isEmpty()

    fun started(): Boolean =
        own || selected.isNotEmpty() || !TextPolicy.blank(text) && options.isEmpty()

    protected fun restore(value: String) {
        if (options.isEmpty() || custom && options.none { it.value == value }) {
            own = options.isNotEmpty()
            text = value
        } else selected.add(value)
    }

    protected fun restore(values: List<String>) {
        for (item in values) {
            if (options.any { it.value == item }) selected.add(item)
            else if (custom) {
                own = true
                text = item
            }
        }
    }

    fun select(value: String) {
        if (multiple) {
            if (!selected.remove(value)) selected.add(value)
        } else {
            selected.clear()
            selected.add(value)
            own = false
        }
    }

    protected fun singleValue(): String = if (editable()) text else selected.firstOrNull() ?: ""

    protected fun values(): Set<String> =
        if (own && !TextPolicy.blank(text)) selected + text else selected

    fun valid(): Boolean {
        if (multiple) {
            val size = values().size
            return size > 0 && size in minimum..maximum
        }
        val value = singleValue()
        if (TextPolicy.blank(value)) return false
        return TextPolicy.codePoints(value) in minimum..maximum
    }

    private fun label(value: String) = options.firstOrNull { it.value == value }?.label ?: value

    fun preview(): String =
        when {
            multiple -> values().joinToString(", ", transform = ::label)
            editable() -> text
            else -> label(singleValue())
        }

    fun editorText(): String = if (editable()) text else preview()
}
