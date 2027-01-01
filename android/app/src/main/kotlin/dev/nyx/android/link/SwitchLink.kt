package dev.nyx.android.link

import dev.nyx.android.link.fake.FakeLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn

/** The [real] link, or a [sample] in its place while there is one. */
@OptIn(ExperimentalCoroutinesApi::class)
class SwitchLink(private val real: NyxLink, scope: CoroutineScope) : NyxLink {
    val sample = MutableStateFlow<FakeLink?>(null)

    private val current: NyxLink get() = sample.value ?: real

    override val state: StateFlow<LinkState> =
        sample.flatMapLatest { (it ?: real).state }.stateIn(scope, SharingStarted.Eagerly, real.state.value)

    /** Without the editors, which the app does not show. */
    override val workspace: StateFlow<Workspace?> =
        sample.flatMapLatest { (it ?: real).workspace }.map { it?.withoutEditors() }
            .stateIn(scope, SharingStarted.Eagerly, real.workspace.value?.withoutEditors())

    override val mac: StateFlow<MacInfo?> =
        sample.flatMapLatest { (it ?: real).mac }.stateIn(scope, SharingStarted.Eagerly, real.mac.value)

    override val features: StateFlow<Set<Feature>?> =
        sample.flatMapLatest { (it ?: real).features }.stateIn(scope, SharingStarted.Eagerly, real.features.value)

    override val limits: StateFlow<Limits> =
        sample.flatMapLatest { (it ?: real).limits }.stateIn(scope, SharingStarted.Eagerly, real.limits.value)

    override val run: StateFlow<Run> =
        sample.flatMapLatest { (it ?: real).run }.stateIn(scope, SharingStarted.Eagerly, real.run.value)

    /** Null unless a sample is shown. */
    val sampleWorkspace: Flow<Workspace?> = sample.flatMapLatest { it?.workspace ?: flowOf(null) }

    override val problems: Flow<String> = sample.flatMapLatest { (it ?: real).problems }

    override val lastAddress: String? get() = current.lastAddress

    override suspend fun readLink(payload: String) = current.readLink(payload)
    override fun pair(code: String) = current.pair(code)
    override fun pairScanned(payload: String) = current.pairScanned(payload)
    override fun pairAt(address: String, code: String) = current.pairAt(address, code)
    override fun pairAgain() = current.pairAgain()
    override fun cancel() = current.cancel()
    override fun retry() = current.retry()
    override fun acknowledgePaired() = current.acknowledgePaired()
    override fun unpair() = current.unpair()
    override fun newTab(window: Long) = current.newTab(window)
    override suspend fun answer(pane: Long, text: String) = current.answer(pane, text)
}
