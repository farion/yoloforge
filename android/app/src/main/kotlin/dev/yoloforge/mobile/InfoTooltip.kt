package dev.yoloforge.mobile

import java.util.Collections

/** Structured information without markup parsing or Android dependencies. */
internal class InfoTooltip @JvmOverloads constructor(
    val title: String, val description: String, sections: List<Section> = emptyList(),
    val component: Component? = null,
) {
    val sections: List<Section> = Collections.unmodifiableList(ArrayList(sections))
    data class Section(val title: String, val body: String) {
        fun title() = title
        fun body() = body
    }

    class Component(
        val status: String, val color: Int, val sync: String, resources: List<String>,
        val activity: String, val notes: String,
    ) {
        val resources: List<String> = Collections.unmodifiableList(ArrayList(resources))
        fun status() = status
        fun color() = color
        fun sync() = sync
        fun resources() = resources
        fun activity() = activity
        fun notes() = notes
        override fun equals(other: Any?) = other is Component && status == other.status &&
            color == other.color && sync == other.sync && resources == other.resources &&
            activity == other.activity && notes == other.notes
        override fun hashCode() = listOf(status, color, sync, resources, activity, notes).hashCode()
    }

    fun title() = title
    fun description() = description
    fun sections() = sections
    fun component() = component

    fun section(title: String, body: String?): InfoTooltip {
        if (body.isNullOrBlank()) return this
        return InfoTooltip(this.title, description, sections + Section(title, body), component)
    }

    fun plainText(): String = buildString {
        append(title)
        component?.let { append('\n').append(it.status) }
        if (description.isNotEmpty()) append('\n').append(description)
        for (section in componentSections() + sections)
            append("\n\n").append(section.title).append('\n').append(section.body)
    }

    fun componentSections(): List<Section> {
        val value = component ?: return emptyList()
        return Collections.unmodifiableList(listOf(
            Section("Sync", value.sync), Section("Ressourcen", value.resources.joinToString("\n")),
            Section("Aktivität", value.activity), Section("Hinweise", value.notes),
        ).filter { it.body.isNotBlank() })
    }

    override fun equals(other: Any?) = other is InfoTooltip && title == other.title &&
        description == other.description && sections == other.sections && component == other.component
    override fun hashCode() = listOf(title, description, sections, component).hashCode()
}
