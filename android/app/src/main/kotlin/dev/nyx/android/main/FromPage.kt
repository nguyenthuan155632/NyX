package dev.nyx.android.main

import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavController

/**
 * Goes somewhere from the page of [entry], once. A page takes taps until it has faded away: a second tap on its way
 * back would take the page below with it, which leaves an empty screen, and one on a row would open that twice.
 */
fun NavController.from(entry: NavBackStackEntry, go: () -> Unit) {
    if (currentBackStackEntry?.id == entry.id) go()
}

/** The way back from the page of [entry]. */
fun NavController.backFrom(entry: NavBackStackEntry): () -> Unit = { from(entry) { popBackStack() } }
