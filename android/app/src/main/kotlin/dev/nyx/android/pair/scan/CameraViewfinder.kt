package dev.nyx.android.pair.scan

import android.util.Log
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.lifecycle.awaitInstance
import androidx.camera.view.PreviewView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.awaitCancellation
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/** The camera picture. Calls [onCode] once, with the text of the first QR code seen. */
@Composable
fun CameraViewfinder(onCode: (String) -> Unit, onFailure: () -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val found by rememberUpdatedState(onCode)
    val failed by rememberUpdatedState(onFailure)
    val view = remember {
        // A texture, not a surface: only a texture is clipped to the rounded frame.
        PreviewView(context).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE }
    }

    LaunchedEffect(owner) {
        val worker = Executors.newSingleThreadExecutor()
        var camera: ProcessCameraProvider? = null
        var analysis: ImageAnalysis? = null
        try {
            camera = ProcessCameraProvider.awaitInstance(context)
            val preview = Preview.Builder().build().apply { surfaceProvider = view.surfaceProvider }
            analysis = qrAnalysis(worker, ContextCompat.getMainExecutor(context)) { found(it) }
            camera.unbindAll()
            camera.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
            awaitCancellation()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w("NyX", "The camera did not start", e)
            failed()
        } finally {
            analysis?.clearAnalyzer()
            camera?.unbindAll()
            worker.shutdown()
        }
    }

    AndroidView(factory = { view }, modifier = modifier)
}

private fun qrAnalysis(worker: Executor, main: Executor, onCode: (String) -> Unit): ImageAnalysis {
    val reader = QrReader()
    val done = AtomicBoolean(false)
    return ImageAnalysis.Builder()
        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
        .build()
        .apply {
            setAnalyzer(worker) { image ->
                val text = image.use { if (done.get()) null else reader.read(it) }
                if (text != null && done.compareAndSet(false, true)) main.execute { onCode(text) }
            }
        }
}

private fun QrReader.read(image: ImageProxy): String? {
    val plane = image.planes[0]
    val bytes = ByteArray(plane.buffer.remaining()).also(plane.buffer::get)
    // The last row may stop short of the stride, which the reader does not expect.
    val whole = plane.rowStride * image.height
    return read(if (bytes.size < whole) bytes.copyOf(whole) else bytes, plane.rowStride, image.width, image.height)
}
