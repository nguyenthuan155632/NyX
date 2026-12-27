package dev.nyx.android.terminal

import android.content.Context
import android.text.InputType
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusEventModifierNode
import androidx.compose.ui.focus.FocusState
import androidx.compose.ui.input.key.KeyInputModifierNode
import androidx.compose.ui.input.key.KeyEvent as ComposeKeyEvent
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.requireView
import androidx.compose.ui.platform.InspectorInfo
import androidx.compose.ui.platform.PlatformTextInputMethodRequest
import androidx.compose.ui.platform.PlatformTextInputModifierNode
import androidx.compose.ui.platform.establishTextInputSession
import androidx.core.view.inputmethod.EditorInfoCompat
import dev.nyx.android.link.TermKey
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Takes what the keyboards send, on the screen or attached. */
interface KeySink {
    /** Returns true when a held key made something else of it than text. */
    fun type(text: String): Boolean

    fun press(key: TermKey, ctrl: Boolean = false, alt: Boolean = false, shift: Boolean = false, again: Boolean = false)

    fun paste()

    /** Gives the way to [end] the word a keyboard holds open, for keys that do not come from it. */
    fun onEndOfWord(end: () -> Unit) = Unit
}

/** Sends typing to [sink] while the terminal has the focus. It goes before the modifier that makes it focusable. */
fun Modifier.terminalInput(sink: KeySink, enabled: Boolean, keyboard: TerminalKeyboard): Modifier =
    this then TerminalInputElement(sink, enabled, keyboard)

private data class TerminalInputElement(
    val sink: KeySink,
    val enabled: Boolean,
    val keyboard: TerminalKeyboard,
) : ModifierNodeElement<TerminalInputNode>() {
    override fun create() = TerminalInputNode(sink, enabled, keyboard)

    override fun update(node: TerminalInputNode) = node.update(sink, enabled, keyboard)

    override fun InspectorInfo.inspectableProperties() {
        name = "terminalInput"
    }
}

internal class TerminalInputNode(
    private var sink: KeySink,
    private var enabled: Boolean,
    private var keyboard: TerminalKeyboard,
) : Modifier.Node(), PlatformTextInputModifierNode, FocusEventModifierNode, KeyInputModifierNode {
    private val composer = Composer()
    private var focused = false
    private var session: Job? = null
    private var view: View? = null
    private var connection: TerminalInputConnection? = null

    /** The keyboard was asked for, and there is no session yet that could show it. */
    private var wanted = false

    override fun onAttach() {
        keyboard.node = this
        sink.onEndOfWord(::endWord)
    }

    override fun onDetach() {
        if (keyboard.node === this) keyboard.node = null
        session = null
        view = null
        connection = null
        focused = false
    }

    fun update(sink: KeySink, enabled: Boolean, keyboard: TerminalKeyboard) {
        if (this.keyboard.node === this) this.keyboard.node = null
        this.keyboard = keyboard
        keyboard.node = this
        val otherPane = this.sink !== sink
        this.sink = sink
        sink.onEndOfWord(::endWord)
        this.enabled = enabled
        if (otherPane) restart()
        follow()
    }

    override fun onFocusEvent(focusState: FocusState) {
        if (focused == focusState.isFocused) return
        focused = focusState.isFocused
        follow()
    }

    /** Listens to the keyboard exactly while there is something to type into. */
    private fun follow() {
        if (focused && enabled) {
            if (session?.isActive == true) return
            session = coroutineScope.launch {
                establishTextInputSession {
                    this@TerminalInputNode.view = view
                    bringUp()
                    startInputMethod(request())
                }
            }
        } else {
            session?.cancel()
            session = null
            view = null
            wanted = false
        }
    }

    fun showKeyboard() {
        wanted = true
        bringUp()
    }

    fun hideKeyboard() {
        wanted = false
        val view = requireView()
        view.inputMethods()?.hideSoftInputFromWindow(view.windowToken, 0)
    }

    private fun bringUp() {
        val view = view ?: return
        if (!wanted || session?.isActive == false) return
        wanted = false
        // Runs once the request of a new session is in place.
        view.post { view.inputMethods()?.showSoftInput(view, 0) }
    }

    /** Makes the keyboard forget the word it holds open. */
    private fun restart() {
        composer.finish()
        val view = view ?: return
        if (session?.isActive == true) view.post { view.inputMethods()?.restartInput(view) }
    }

    /** Another key comes in between. What the keyboard does to its word after that would hit the wrong letters. */
    private fun endWord() {
        composer.finish()
        if (connection?.forget() == true) restart()
    }

    private fun request() = PlatformTextInputMethodRequest { attributes ->
        // An address, as in plain text some keyboards put a space after each full stop: "review. sh". Not a password:
        // keyboards that build letters from several keys keep doing so.
        attributes.inputType = InputType.TYPE_CLASS_TEXT or
            InputType.TYPE_TEXT_VARIATION_URI or
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        attributes.imeOptions = EditorInfo.IME_ACTION_NONE or
            EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        attributes.initialSelStart = 0
        attributes.initialSelEnd = 0
        EditorInfoCompat.setInitialSurroundingText(attributes, "")
        composer.finish()
        TerminalInputConnection(checkNotNull(view), composer, { sink }, ::restart).also { connection = it }
    }

    override fun onKeyEvent(event: ComposeKeyEvent): Boolean {
        if (!enabled) return false
        val native = event.nativeKeyEvent
        val stroke = hardwareStroke(native.keyCode, native.metaState, native::getUnicodeChar) ?: return false
        if (native.action == KeyEvent.ACTION_DOWN) {
            // A key of an attached keyboard ends the word of the one on the screen.
            endWord()
            when (stroke) {
                is Stroke.Text -> sink.type(stroke.text)
                is Stroke.Press -> {
                    val again = native.repeatCount > 0
                    sink.press(stroke.key, stroke.ctrl, stroke.alt, stroke.shift, again)
                }
            }
        }
        return true
    }

    override fun onPreKeyEvent(event: ComposeKeyEvent) = false
}

private fun View.inputMethods() = context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
