package dev.nyx.android.design

import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics

/** What is read aloud for something without a text of its own. */
fun Modifier.described(text: String): Modifier = semantics { contentDescription = text }
