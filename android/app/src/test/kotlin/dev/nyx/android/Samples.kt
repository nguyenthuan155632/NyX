package dev.nyx.android

import dev.nyx.android.link.fake.FakeLink

/** The sample Mac in the place of the real one, from the first call on. */
fun AppContainer.sampleLink(): FakeLink {
    if (link.sample.value == null) useSample(true)
    return checkNotNull(link.sample.value)
}
