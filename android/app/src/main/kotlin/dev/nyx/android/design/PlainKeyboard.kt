package dev.nyx.android.design

import android.text.InputType
import androidx.compose.runtime.Composable
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.PlatformTextInputInterceptor
import androidx.compose.ui.platform.PlatformTextInputMethodRequest

/**
 * Text fields in [content] get every key as it was pressed. Keyboards for some languages build letters from
 * several keys (a Vietnamese one turns "aa" into "â" and "dd" into "đ"), which ruins a code or an address, and
 * they do so even when a field asks for no suggestions. They stop for a password that is shown.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun PlainKeyboard(content: @Composable () -> Unit) = InterceptPlatformTextInput(AsVisiblePassword, content)

private const val KEYS_ONLY = InputType.TYPE_CLASS_TEXT or
    InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or
    InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS

@OptIn(ExperimentalComposeUiApi::class)
private val AsVisiblePassword = PlatformTextInputInterceptor { request, next ->
    next.startInputMethod(
        PlatformTextInputMethodRequest { attributes ->
            request.createInputConnection(attributes).also {
                val capitals = attributes.inputType and InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS
                attributes.inputType = KEYS_ONLY or capitals
            }
        },
    )
}
