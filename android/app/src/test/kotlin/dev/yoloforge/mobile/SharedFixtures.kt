package dev.yoloforge.mobile

/** Desktop and Android contract examples from the shared test resource directory. */
internal object SharedFixtures {
    fun read(name: String): String =
        requireNotNull(javaClass.getResource("/$name")) { "Missing shared fixture: $name" }
            .readText()
}
