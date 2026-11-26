package dev.samespot

import android.view.OrientationEventListener
import android.view.Surface
import android.view.View
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraState
import androidx.camera.core.ImageCapture
import androidx.camera.core.ImageCaptureException
import androidx.camera.core.Preview
import androidx.camera.core.UseCaseGroup
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Observer
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.io.File

// PreviewView owns the actual pixel viewport, including its display rotation and rounding.
@Composable
fun CameraFrame(modifier: Modifier, retry: Int, ready: (ImageCapture?) -> Unit, failed: (Boolean) -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val main = remember(context) { ContextCompat.getMainExecutor(context) }
    val view = remember(context) {
        PreviewView(context).apply {
            implementationMode = PreviewView.ImplementationMode.COMPATIBLE
            scaleType = PreviewView.ScaleType.FILL_CENTER
        }
    }
    val onReady by rememberUpdatedState(ready)
    val onFailure by rememberUpdatedState(failed)
    AndroidView(factory = { view }, modifier = modifier)
    DisposableEffect(view, owner, retry) {
        var active = true
        var provider: ProcessCameraProvider? = null
        var preview: Preview? = null
        var image: ImageCapture? = null
        var cameraState: androidx.lifecycle.LiveData<CameraState>? = null
        var opened = false
        var streaming = false
        var lastGeometry: Triple<Int, Int, Int>? = null
        val report = { onReady(if (opened && streaming) image else null) }
        val streamObserver = Observer<PreviewView.StreamState> {
            streaming = it == PreviewView.StreamState.STREAMING
            report()
        }
        val cameraObserver = Observer<CameraState> {
            opened = it.type == CameraState.Type.OPEN && it.error == null
            onFailure(it.error != null)
            report()
        }
        fun bind() {
            val p = provider ?: return
            val viewport = view.viewPort ?: return
            val rotation = view.display?.rotation ?: Surface.ROTATION_0
            val geometry = Triple(view.width, view.height, rotation)
            if (!active || lastGeometry == geometry) return
            lastGeometry = geometry
            opened = false
            streaming = false
            onReady(null)
            cameraState?.removeObserver(cameraObserver)
            preview?.let { p.unbind(it) }
            image?.let { p.unbind(it) }
            try {
                val feed = Preview.Builder().setTargetRotation(rotation).build()
                val still = ImageCapture.Builder().setTargetRotation(rotation).build()
                preview = feed
                image = still
                feed.surfaceProvider = view.surfaceProvider
                val group = UseCaseGroup.Builder().setViewPort(viewport)
                    .addUseCase(feed).addUseCase(still).build()
                val camera = p.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, group)
                cameraState = camera.cameraInfo.cameraState
                cameraState.observe(owner, cameraObserver)
                onFailure(false)
            } catch (error: Exception) {
                android.util.Log.w("SameSpot", "Camera unavailable", error)
                onFailure(true)
            }
        }
        val layout = View.OnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> bind() }
        val orientation = object : OrientationEventListener(context) {
            override fun onOrientationChanged(angle: Int) { bind() }
        }
        view.addOnLayoutChangeListener(layout)
        view.previewStreamState.observe(owner, streamObserver)
        orientation.enable()
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({
            if (active) try { provider = future.get(); bind() }
            catch (error: Exception) { onFailure(true) }
        }, main)
        onDispose {
            active = false
            orientation.disable()
            view.removeOnLayoutChangeListener(layout)
            view.previewStreamState.removeObserver(streamObserver)
            cameraState?.removeObserver(cameraObserver)
            preview?.let { provider?.unbind(it) }
            image?.let { provider?.unbind(it) }
            onReady(null)
        }
    }
}

fun ImageCapture.save(file: File, context: android.content.Context, done: (Throwable?) -> Unit) {
    // The CameraX file writer applies the viewport crop and records orientation in EXIF.
    takePicture(ImageCapture.OutputFileOptions.Builder(file).build(), ContextCompat.getMainExecutor(context),
        object : ImageCapture.OnImageSavedCallback {
            override fun onImageSaved(result: ImageCapture.OutputFileResults) = done(null)
            override fun onError(exception: ImageCaptureException) = done(exception)
        })
}
