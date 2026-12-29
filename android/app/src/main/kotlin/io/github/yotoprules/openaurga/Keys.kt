package io.github.yotoprules.openaurga

import android.content.Context
import android.text.InputType
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager

/** Key codes as USB numbers them. */
object Hid {
    const val CTRL = 0x01
    const val SHIFT = 0x02
    const val ALT = 0x04
    const val WIN = 0x08

    const val ENTER = 0x28
    const val ESC = 0x29
    const val BACKSPACE = 0x2a
    const val TAB = 0x2b
    const val F1 = 0x3a
    const val DELETE = 0x4c
    const val LEFT_WIN = 0xe3

    private val codes = HashMap<Int, Int>().apply {
        for (i in 0..25) put(KeyEvent.KEYCODE_A + i, 4 + i)
        for (i in 0..8) put(KeyEvent.KEYCODE_1 + i, 0x1e + i)
        put(KeyEvent.KEYCODE_0, 0x27)
        for (i in 0..11) put(KeyEvent.KEYCODE_F1 + i, F1 + i)
        for (i in 0..8) put(KeyEvent.KEYCODE_NUMPAD_1 + i, 0x59 + i)
        put(KeyEvent.KEYCODE_NUMPAD_0, 0x62)
        for ((code, hid) in listOf(
            KeyEvent.KEYCODE_ENTER to ENTER, KeyEvent.KEYCODE_ESCAPE to ESC, KeyEvent.KEYCODE_DEL to BACKSPACE,
            KeyEvent.KEYCODE_TAB to TAB, KeyEvent.KEYCODE_SPACE to 0x2c, KeyEvent.KEYCODE_MINUS to 0x2d,
            KeyEvent.KEYCODE_EQUALS to 0x2e, KeyEvent.KEYCODE_LEFT_BRACKET to 0x2f, KeyEvent.KEYCODE_RIGHT_BRACKET to 0x30,
            KeyEvent.KEYCODE_BACKSLASH to 0x31, KeyEvent.KEYCODE_SEMICOLON to 0x33, KeyEvent.KEYCODE_APOSTROPHE to 0x34,
            KeyEvent.KEYCODE_GRAVE to 0x35, KeyEvent.KEYCODE_COMMA to 0x36, KeyEvent.KEYCODE_PERIOD to 0x37,
            KeyEvent.KEYCODE_SLASH to 0x38, KeyEvent.KEYCODE_CAPS_LOCK to 0x39, KeyEvent.KEYCODE_SYSRQ to 0x46,
            KeyEvent.KEYCODE_SCROLL_LOCK to 0x47, KeyEvent.KEYCODE_BREAK to 0x48, KeyEvent.KEYCODE_INSERT to 0x49,
            KeyEvent.KEYCODE_MOVE_HOME to 0x4a, KeyEvent.KEYCODE_PAGE_UP to 0x4b, KeyEvent.KEYCODE_FORWARD_DEL to DELETE,
            KeyEvent.KEYCODE_MOVE_END to 0x4d, KeyEvent.KEYCODE_PAGE_DOWN to 0x4e, KeyEvent.KEYCODE_DPAD_RIGHT to 0x4f,
            KeyEvent.KEYCODE_DPAD_LEFT to 0x50, KeyEvent.KEYCODE_DPAD_DOWN to 0x51, KeyEvent.KEYCODE_DPAD_UP to 0x52,
            KeyEvent.KEYCODE_NUM_LOCK to 0x53, KeyEvent.KEYCODE_NUMPAD_DIVIDE to 0x54, KeyEvent.KEYCODE_NUMPAD_MULTIPLY to 0x55,
            KeyEvent.KEYCODE_NUMPAD_SUBTRACT to 0x56, KeyEvent.KEYCODE_NUMPAD_ADD to 0x57, KeyEvent.KEYCODE_NUMPAD_ENTER to 0x58,
            KeyEvent.KEYCODE_NUMPAD_DOT to 0x63, KeyEvent.KEYCODE_MENU to 0x65, KeyEvent.KEYCODE_YEN to 0x89,
            KeyEvent.KEYCODE_RO to 0x87, KeyEvent.KEYCODE_HENKAN to 0x8a, KeyEvent.KEYCODE_MUHENKAN to 0x8b,
            KeyEvent.KEYCODE_KATAKANA_HIRAGANA to 0x88,
            KeyEvent.KEYCODE_CTRL_LEFT to 0xe0, KeyEvent.KEYCODE_SHIFT_LEFT to 0xe1, KeyEvent.KEYCODE_ALT_LEFT to 0xe2,
            KeyEvent.KEYCODE_META_LEFT to LEFT_WIN, KeyEvent.KEYCODE_CTRL_RIGHT to 0xe4, KeyEvent.KEYCODE_SHIFT_RIGHT to 0xe5,
            KeyEvent.KEYCODE_ALT_RIGHT to 0xe6, KeyEvent.KEYCODE_META_RIGHT to 0xe7,
        )) put(code, hid)
    }

    /** Extra key between the left Shift and Z on European keyboards. Android gives it the code of the backslash key. */
    private const val SCAN_102ND = 86

    fun of(e: KeyEvent): Int? = if (e.scanCode == SCAN_102ND) 0x64 else codes[e.keyCode]
}

/**
 * Text that the keyboard on the screen is still working on. Suggestions and swiping change words after the
 * fact, so this works out what to delete and type to get from the old text to the new one.
 */
class Composing(private val type: (String) -> Unit, private val delete: (Int) -> Unit) {
    private var now = ""

    fun change(text: String) {
        val same = now.commonPrefixWith(text)
        val gone = now.substring(same.length)
        if (gone.isNotEmpty()) delete(gone.codePointCount(0, gone.length))
        if (text.length > same.length) type(text.substring(same.length))
        now = text
    }

    fun commit(text: String) {
        change(text)
        now = ""
    }

    fun finish() {
        now = ""
    }
}

/** Has no looks. It holds the focus and takes what the keyboard on the screen types. */
class Typing(context: Context) : View(context) {
    interface Listener {
        fun typed(text: String)
        fun deleted(count: Int)
        fun key(e: KeyEvent): Boolean
    }

    var listener: Listener? = null
    private val manager = context.getSystemService(InputMethodManager::class.java)

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun show() {
        requestFocus()
        manager.showSoftInput(this, 0)
    }

    fun hide() {
        manager.hideSoftInputFromWindow(windowToken, 0)
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(info: EditorInfo): InputConnection {
        // Looks like a password that can be seen, which keeps most keyboards from suggesting or learning words.
        info.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        info.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_ACTION_NONE
        val composing = Composing({ listener?.typed(it) }, { listener?.deleted(it) })
        return object : BaseInputConnection(this, false) {
            override fun commitText(text: CharSequence, cursor: Int): Boolean {
                composing.commit(text.toString())
                return true
            }

            override fun setComposingText(text: CharSequence, cursor: Int): Boolean {
                composing.change(text.toString())
                return true
            }

            override fun finishComposingText(): Boolean {
                composing.finish()
                return true
            }

            override fun deleteSurroundingText(before: Int, after: Int): Boolean {
                composing.finish()
                if (before > 0) listener?.deleted(before)
                return true
            }

            override fun performEditorAction(action: Int): Boolean {
                composing.finish()
                listener?.typed("\n")
                return true
            }

            override fun sendKeyEvent(e: KeyEvent): Boolean {
                composing.finish()
                return listener?.key(e) ?: false
            }
        }
    }
}
