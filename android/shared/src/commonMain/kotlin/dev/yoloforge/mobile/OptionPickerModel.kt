package dev.yoloforge.mobile

data class McpChoice(val id: String, val name: String, val required: Boolean)

/** Dialog-local edits: closing without a commit never changes the caller's selection. */
class ChoicePickerModel(labels: List<String>, selected: Int) {
    val labels: List<String> = labels.toList()
    var selected: Int = if (selected in labels.indices) selected else -1
        private set

    fun select(index: Int) {
        require(index in labels.indices)
        selected = index
    }

    fun valid(): Boolean = selected in labels.indices
}

data class McpPickerUiState(
    val choices: List<McpChoice>,
    val selected: Set<String>,
    val catalogKnown: Boolean,
) {
    fun checked(choice: McpChoice): Boolean = choice.required || choice.id in selected
}

class McpPickerModel(choices: List<McpChoice>, selected: Collection<String>) {
    var choices: List<McpChoice> = choices.toList()
        private set

    private var catalogKnown = choices.isNotEmpty()
    private val selected = LinkedHashSet(selected)

    // The catalog arrives independently. Do not erase a saved server selection merely
    // because the initial dialog has no catalog yet; a fresh catalog can revoke IDs.
    init {
        this.selected.removeAll(choices.filter { it.required }.map { it.id }.toSet())
    }

    fun toggle(id: String, checked: Boolean) {
        if (choices.none { it.id == id && !it.required }) return
        if (checked) selected.add(id) else selected.remove(id)
    }

    fun selection(): Set<String> = buildSet { addAll(selected) }

    fun snapshot(): McpPickerUiState = McpPickerUiState(choices, selection(), catalogKnown)

    fun refresh(next: List<McpChoice>, selectNewDefaults: Boolean) {
        val oldIds = choices.map { it.id }.toSet()
        choices = next.toList()
        catalogKnown = true
        retainOptional()
        if (selectNewDefaults) {
            for (choice in choices) if (!choice.required && choice.id !in oldIds)
                selected.add(choice.id)
        }
    }

    private fun retainOptional() {
        selected.retainAll(choices.filter { !it.required }.map { it.id }.toSet())
    }
}

class PickerCompletion {
    private var closed = false

    fun claim(): Boolean {
        if (closed) return false
        closed = true
        return true
    }

    fun close() {
        closed = true
    }

    fun open(): Boolean = !closed
}
