package dev.nyx.android.pair

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxType

/** For a Mac that was not found on the network: its Tailscale name or IP address, and the code. */
@Composable
fun AddressScreen(
    address: String,
    onAddress: (String) -> Unit,
    entry: CodeEntry,
    onEntry: (CodeEntry) -> Unit,
    onPair: () -> Unit,
    onBack: () -> Unit,
) {
    val ready = address.isNotBlank() && entry.isComplete
    FormPage(
        top = { BackBar(onBack) },
        intro = {
            Text(stringResource(R.string.pair_enter_address), Modifier.semantics { heading() }, style = NyxType.title)
            Spacer(Modifier.height(8.dp))
            Text(
                stringResource(R.string.pair_address_text),
                style = NyxType.hint,
                color = Nyx.colors.muted,
            )
            Spacer(Modifier.height(24.dp))
        },
        actions = { NyxButton(stringResource(R.string.pair), onPair, Modifier.fillMaxWidth(), enabled = ready) },
    ) {
        NyxField(
            value = address,
            onChange = onAddress,
            label = stringResource(R.string.pair_address_label),
            placeholder = stringResource(R.string.pair_address_example),
            style = NyxType.path.copy(fontSize = NyxType.message.fontSize, lineHeight = NyxType.message.lineHeight),
            options = KeyboardOptions(
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Next,
            ),
        )
        Spacer(Modifier.height(24.dp))
        Text(stringResource(R.string.pair_address_code), style = NyxType.label, color = Nyx.colors.muted)
        Spacer(Modifier.height(10.dp))
        CodeBoxes(entry, onEntry, onDone = { if (ready) onPair() }, alone = false)
        Spacer(Modifier.height(16.dp))
    }
}
