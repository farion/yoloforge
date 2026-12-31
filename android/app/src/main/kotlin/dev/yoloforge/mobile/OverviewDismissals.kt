package dev.yoloforge.mobile

/** Optimistic visibility, still scoped by Factory endpoint and Intent ID. */
internal class OverviewDismissals {
    private val hidden = HashSet<String>()
    private val returning = HashSet<String>()
    private val errors = HashMap<String, String>()

    fun begin(key: String) {
        hidden.add(key)
        returning.remove(key)
        errors.remove(key)
    }

    fun failed(key: String, error: String) {
        if (hidden.remove(key)) returning.add(key)
        errors[key] = error
    }

    fun succeeded(key: String) {
        begin(key)
    }

    fun hidden(key: String): Boolean = key in hidden

    fun takeReturn(key: String): Boolean = returning.remove(key)

    fun error(key: String): String? = errors[key]
}
