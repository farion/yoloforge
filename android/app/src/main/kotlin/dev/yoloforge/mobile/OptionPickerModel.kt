package dev.yoloforge.mobile

import java.util.Collections

/** Dialog-local edits: closing without a commit never changes the caller's selection. */
internal class ChoicePickerModel(labels: List<String>, selected: Int) {
    val labels: List<String> = labels.toList()
    var selected: Int = if (selected in labels.indices) selected else -1
        private set

    fun select(index: Int) {
        require(index in labels.indices)
        selected = index
    }

    fun valid(): Boolean = selected in labels.indices
}

internal data class McpPickerUiState(val choices: List<DirectOptions.Mcp>, val selected: Set<String>, val catalogKnown: Boolean)

internal class McpPickerModel(choices: List<DirectOptions.Mcp>, selected: Collection<String>) {
    var choices: List<DirectOptions.Mcp> = choices.toList()
        private set
    private var catalogKnown = choices.isNotEmpty()
    private val selected = LinkedHashSet(selected)

    // The catalog arrives independently. Do not erase a saved server selection merely
    // because the initial dialog has no catalog yet; a fresh catalog can revoke IDs.
    init { this.selected.removeAll(choices.filter { it.required() }.map { it.id() }.toSet()) }

    fun checked(id: String): Boolean = choices.any { it.id() == id && (it.required() || id in selected) }

    fun toggle(id: String, checked: Boolean) {
        if (choices.none { it.id() == id && !it.required() }) return
        if (checked) selected.add(id) else selected.remove(id)
    }

    fun selection(): Set<String> = Collections.unmodifiableSet(LinkedHashSet(selected))
    fun snapshot(): McpPickerUiState = McpPickerUiState(choices, selection(), catalogKnown)

    fun refresh(next: List<DirectOptions.Mcp>, selectNewDefaults: Boolean) {
        val oldIds = choices.map { it.id() }.toSet()
        choices = next.toList()
        catalogKnown = true
        retainOptional()
        if (selectNewDefaults) {
            for (choice in choices) if (!choice.required() && choice.id() !in oldIds) selected.add(choice.id())
        }
    }

    private fun retainOptional() {
        selected.retainAll(choices.filter { !it.required() }.map { it.id() }.toSet())
    }
}

internal class PickerCompletion {
    private var closed = false

    fun claim(): Boolean {
        if (closed) return false
        closed = true
        return true
    }

    fun close() { closed = true }
    fun open(): Boolean = !closed
}
