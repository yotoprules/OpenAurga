package io.github.yotoprules.openaurga

/**
 * The texts in the user's language. The code holds the English ones, and the translations are in the folder `lang`.
 * `tools/translations.py` finds every text that is given to [t] or [mark].
 */
object Words {
    private var own = emptyMap<String, String>()

    /** The code of the language in use. */
    var code = "en"
        private set

    /** Uses the language with the code `choice`, or if it is empty, the first one that fits the system's. */
    fun use(choice: String, locales: List<String>) {
        val all = Native.language(choice, locales.toTypedArray())
        code = all[0]
        own = (1 until all.size step 2).associate { all[it] to all[it + 1] }
    }

    fun find(text: String) = own[text] ?: text
}

private val BLANK = Regex("""\{(\w+)\}""")

/** The text in the user's language. Each `{name}` in it becomes the value that comes with that name. */
fun t(text: String, vararg with: Pair<String, Any?>): String {
    val found = Words.find(text)
    if (with.isEmpty()) return found
    val values = with.toMap()
    // All at once, so that a value that looks like a blank stays as it is.
    return BLANK.replace(found) { if (it.groupValues[1] in values) values[it.groupValues[1]].toString() else it.value }
}

/** Marks a text that is given to [t] later. */
fun mark(text: String) = text
