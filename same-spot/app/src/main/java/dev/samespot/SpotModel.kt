package dev.samespot

import android.app.Application
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

enum class Page { Start, Align, Compare, Sample }

class SpotModel(app: Application, private val saved: SavedStateHandle) : AndroidViewModel(app) {
    val album = Album(app)
    var library by mutableStateOf(album.read())
        private set
    var page by mutableStateOf(saved.get<String>("page")?.let { Page.valueOf(it) } ?: Page.Start)
        private set
    var opacity by mutableStateOf(library.opacity)
        private set
    var split by mutableStateOf(saved.get<Float>("split") ?: library.divider)
        private set
    var busy by mutableStateOf(false)
        private set
    var initialized by mutableStateOf(false)
        private set
    var message by mutableStateOf<String?>(null)
        private set

    init { prepare() }

    fun prepare() = work("Couldn’t load photos. Try again.") {
        withContext(Dispatchers.IO) { album.prepare() }
        library = album.read()
        if (page == Page.Align && library.draft == null) navigate(if (library.completed != null) Page.Compare else Page.Start)
        if (page == Page.Compare && library.completed == null) navigate(Page.Start)
        initialized = true
    }

    private fun work(failure: String, block: suspend () -> Unit) {
        if (busy) return
        busy = true
        message = null
        viewModelScope.launch {
            try { block() }
            catch (error: CancellationException) { throw error }
            catch (error: Exception) {
                android.util.Log.w("SameSpot", failure, error)
                message = failure
            } finally { busy = false }
        }
    }

    private fun navigate(destination: Page) {
        page = destination
        saved["page"] = destination.name
        message = null
    }

    fun choose(uri: Uri) = work("Couldn’t open this photo") {
        withContext(Dispatchers.IO) { album.import(uri) }
        openAlignment(Page.Start)
    }

    fun resumeDraft() = openAlignment(Page.Start)

    private fun openAlignment(origin: Page) {
        saved["origin"] = origin.name
        library = album.read()
        opacity = library.opacity
        navigate(Page.Align)
    }

    fun compare(sample: Boolean) {
        split = if (sample) .5f else library.divider
        saved["split"] = split
        navigate(if (sample) Page.Sample else Page.Compare)
    }

    fun retake() {
        val origin = page
        val source = if (origin == Page.Sample) album.sample.then else library.completed?.then ?: return
        val startOpacity = if (origin == Page.Sample) .5f else library.completedOpacity
        work("Couldn’t open this reference. Try again.") {
            withContext(Dispatchers.IO) { album.begin(source, startOpacity) }
            openAlignment(origin)
        }
    }

    fun adjustOpacity(value: Float) {
        opacity = value.coerceIn(0f, 1f)
        album.opacity(opacity)
    }

    fun moveDivider(value: Float) {
        split = value.coerceIn(0f, 1f)
        saved["split"] = split
        if (page == Page.Compare) album.divider(split)
    }

    fun start() {
        if (!busy) navigate(Page.Start)
    }

    fun back() {
        if (busy) return
        library = album.read()
        if (page == Page.Align) {
            val origin = saved.get<String>("origin")?.let { Page.valueOf(it) } ?: Page.Start
            navigate(origin)
        } else navigate(Page.Start)
    }

    fun capture(take: (File, (Throwable?) -> Unit) -> Unit) {
        val ref = library.draft ?: return
        if (busy) return
        val output = album.newFile()
        busy = true
        message = null
        val finish: (Throwable?) -> Unit = { error ->
            viewModelScope.launch {
                try {
                    if (error != null) throw error
                    withContext(Dispatchers.IO) { album.complete(ref, output) }
                    library = album.read()
                    compare(false)
                } catch (failure: Exception) {
                    output.delete()
                    message = "Couldn’t save the photo. Try the shutter again."
                    android.util.Log.w("SameSpot", "Capture", failure)
                } finally { busy = false }
            }
        }
        try { take(output, finish) } catch (error: Exception) { finish(error) }
    }

    fun share(deliver: (File) -> Unit) {
        val pair = if (page == Page.Sample) album.sample else library.completed ?: return
        work("Couldn’t share this pair. Try again.") {
            val result = withContext(Dispatchers.IO) { album.export(pair) }
            deliver(result)
        }
    }
}
