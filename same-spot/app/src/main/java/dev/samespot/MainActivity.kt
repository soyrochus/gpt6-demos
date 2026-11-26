package dev.samespot

import android.Manifest
import android.content.ClipData
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.camera.core.ImageCapture
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.roundToInt

private val Amber = Color(0xFFF5B860)
private val Ink = Color(0xFF1B1A17)
private val Paper = Color(0xFFF7F1E6)
private val Muted = Color(0xFFC9C2B7)
private val buttonShape = RoundedCornerShape(10.dp)

class MainActivity : ComponentActivity() {
    private val model: SpotModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(androidx.activity.SystemBarStyle.dark(android.graphics.Color.TRANSPARENT))
        setContent {
            MaterialTheme(colorScheme = darkColorScheme(primary = Amber, onPrimary = Ink,
                background = Ink, surface = Ink, onSurface = Paper, onBackground = Paper)) {
                Surface(Modifier.fillMaxSize(), color = Ink) {
                    App(model, this)
                }
            }
        }
    }

    fun shareFile(file: File) {
        val uri = FileProvider.getUriForFile(this, "$packageName.shares", file)
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "image/jpeg"
            putExtra(Intent.EXTRA_STREAM, uri)
            clipData = ClipData.newUri(contentResolver, "Same Spot", uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        startActivity(Intent.createChooser(send, "Share pair"))
    }
}

@Composable
private fun App(model: SpotModel, activity: MainActivity) {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) model.choose(uri)
    }
    BackHandler(enabled = model.page != Page.Start || model.busy) { model.back() }
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically) {
            if (model.page != Page.Start) {
                IconButton(onClick = model::back, enabled = !model.busy) {
                    Canvas(Modifier.size(24.dp).semantics { contentDescription = "Back" }) {
                        val middle = size.height / 2
                        val tip = Offset(size.width * .15f, middle)
                        drawLine(Paper, tip, Offset(size.width * .9f, middle), 2.dp.toPx())
                        drawLine(Paper, tip, Offset(middle, size.height * .15f), 2.dp.toPx())
                        drawLine(Paper, tip, Offset(middle, size.height * .85f), 2.dp.toPx())
                    }
                }
            }
            val title = when (model.page) {
                Page.Start -> "Same Spot"
                Page.Align -> "Align"
                else -> "Compare"
            }
            Text(title, Modifier.padding(horizontal = 8.dp, vertical = 4.dp).semantics { heading() },
                fontSize = if (model.page == Page.Start) 32.sp else 23.sp,
                fontWeight = if (model.page == Page.Start) FontWeight.Bold else FontWeight.Medium)
        }
        model.message?.let { Status(it) }
        if (!model.initialized) {
            if (!model.busy) Action("Try again", model::prepare)
        } else when (model.page) {
            Page.Start -> Start(model) {
                picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
            }
            Page.Align -> Align(model, activity)
            Page.Sample, Page.Compare -> {
                val pair = if (model.page == Page.Sample) model.album.sample else model.library.completed
                if (pair != null) Compare(model, pair) { model.share(activity::shareFile) }
            }
        }
    }
}

@Composable
private fun Status(text: String) {
    Text(text, Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 4.dp)
        .semantics { liveRegion = LiveRegionMode.Polite }, color = Amber)
}

@Composable
private fun Action(label: String, click: () -> Unit, primary: Boolean = true, enabled: Boolean = true) {
    val modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
    if (primary) Button(click, modifier, enabled, shape = buttonShape) {
        Text(label, fontWeight = FontWeight.SemiBold)
    } else OutlinedButton(click, modifier, enabled, shape = buttonShape,
        border = BorderStroke(1.dp, Amber.copy(alpha = if (enabled) .8f else .3f))) {
        Text(label, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun Workbench(photo: @Composable () -> Unit, controls: @Composable ColumnScope.() -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val h = maxHeight
        if (maxWidth > maxHeight) {
            val railWidth = minOf(maxWidth * .4f, 320.dp)
            Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) { photo() }
                Column(Modifier.width(railWidth).verticalScroll(rememberScrollState())
                    .padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally, content = controls)
            }
        } else {
            Column(Modifier.fillMaxSize()) {
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) { photo() }
                Column(Modifier.fillMaxWidth().heightIn(max = h * .52f).verticalScroll(rememberScrollState())
                    .padding(horizontal = 18.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally, content = controls)
            }
        }
    }
}

private data class Picture(val pixels: ImageBitmap, val aspect: Float)

@Composable
private fun picture(file: File): Picture? {
    val result by produceState<Picture?>(null, file) {
        value = withContext(Dispatchers.IO) {
            val aspect = Photos.size(file).aspect
            Picture(Photos.decode(file, 1600).asImageBitmap(), aspect)
        }
    }
    return result
}

@Composable
private fun Frame(aspect: Float, modifier: Modifier = Modifier, content: @Composable BoxScope.() -> Unit) {
    BoxWithConstraints(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        val width = minOf(maxWidth, maxHeight * aspect)
        Box(Modifier.size(width, width / aspect).clipToBounds(), content = content)
    }
}

@Composable
private fun Start(model: SpotModel, choose: () -> Unit) {
    val sample = picture(model.album.file(model.album.sample.then))
    Workbench(photo = {
        if (sample != null) Frame(sample.aspect, Modifier.padding(horizontal = 18.dp, vertical = 6.dp)) {
            Image(sample.pixels, "Valencia street corner", Modifier.fillMaxSize().border(2.dp, Paper),
                contentScale = ContentScale.Fit)
        }
    }) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Sample reference", fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            Text("Valencia street corner", fontSize = 14.sp, color = Muted)
        }
        Action(if (model.busy) "Opening photo…" else "Choose a photo", choose, enabled = !model.busy)
        Action("Try the sample", { model.compare(true) }, false, !model.busy)
        if (model.library.draft != null) Action("Resume alignment", model::resumeDraft, false, !model.busy)
        if (model.library.completed != null) Action("Resume comparison", { model.compare(false) }, false, !model.busy)
    }
}

@Composable
private fun Align(model: SpotModel, activity: MainActivity) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    fun allowed() = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
    var granted by remember { mutableStateOf(allowed()) }
    val prefs = remember { context.getSharedPreferences("permissions", 0) }
    var asked by remember { mutableStateOf(prefs.getBoolean("asked", false)) }
    var blocked by remember { mutableStateOf(false) }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        granted = it
        blocked = !it && !activity.shouldShowRequestPermissionRationale(Manifest.permission.CAMERA)
    }
    fun ask() {
        asked = true
        prefs.edit().putBoolean("asked", true).apply()
        request.launch(Manifest.permission.CAMERA)
    }
    LaunchedEffect(Unit) { if (!granted && !asked) ask() }
    DisposableEffect(owner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                granted = allowed()
                blocked = asked && !granted && !activity.shouldShowRequestPermissionRationale(Manifest.permission.CAMERA)
            }
        }
        owner.lifecycle.addObserver(observer)
        onDispose { owner.lifecycle.removeObserver(observer) }
    }
    var bound by remember { mutableStateOf<ImageCapture?>(null) }
    var failed by remember { mutableStateOf(false) }
    var retry by remember { mutableIntStateOf(0) }
    val ref = model.library.draft ?: return
    val reference = picture(model.album.file(ref))
    Workbench(photo = {
        if (reference != null) Frame(reference.aspect) {
            if (granted) CameraFrame(Modifier.fillMaxSize(), retry, { bound = it }, { failed = it })
            Image(reference.pixels, "Reference photograph",
                Modifier.fillMaxSize().graphicsLayer { alpha = if (granted) model.opacity else 1f },
                contentScale = ContentScale.Fit)
        }
    }) {
        if (!granted) {
            Text("Camera access lets you align your photo with the live scene.")
            Action(if (blocked) "Open settings" else "Allow camera", {
                if (blocked) activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.parse("package:${activity.packageName}"))) else ask()
            })
            Action("Back to start", model::start, false)
        } else {
            if (failed) {
                Status("Rear camera unavailable. Close other camera apps and try again.")
                Action("Retry camera", { failed = false; retry++ }, false)
                Action("Back to start", model::start, false)
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("Reference opacity", fontWeight = FontWeight.Medium)
                Text("${(model.opacity * 100).roundToInt()}%", color = Amber)
            }
            Slider(value = model.opacity, onValueChange = model::adjustOpacity, steps = 99,
                colors = SliderDefaults.colors(activeTickColor = Color.Transparent, inactiveTickColor = Color.Transparent),
                modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Reference opacity" })
            if (model.busy) Status("Saving photo…")
            val shutter = bound
            Box(Modifier.size(64.dp).clip(CircleShape)
                .clickable(enabled = shutter != null && !model.busy, role = Role.Button) {
                    if (shutter != null) model.capture { file, done -> shutter.save(file, context, done) }
                }.semantics { contentDescription = "Take photo" }
                .border(2.dp, Paper.copy(alpha = if (shutter != null) 1f else .4f), CircleShape)
                .padding(5.dp).background(if (shutter != null) Paper else Muted.copy(.4f), CircleShape))
        }
    }
}

@Composable
private fun Compare(model: SpotModel, pair: PairFiles, share: () -> Unit) {
    val then = picture(model.album.file(pair.then))
    val now = picture(model.album.file(pair.now))
    Workbench(photo = {
        if (then != null && now != null) Frame(then.aspect) {
            Wipe(then.pixels, now.pixels, model.split, model::moveDivider)
        }
    }) {
        if (model.busy) Status("Preparing pair…")
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.weight(1f)) {
                Action(if (model.page == Page.Sample) "Use this reference" else "Retake", model::retake, false, !model.busy)
            }
            Box(Modifier.weight(1f)) { Action("Share pair", share, enabled = !model.busy) }
        }
    }
}

@Composable
private fun Wipe(then: ImageBitmap, now: ImageBitmap, split: Float, change: (Float) -> Unit) {
    Box(Modifier.fillMaxSize().pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown()
            down.consume()
            change(down.position.x / size.width)
            do {
                val point = awaitPointerEvent().changes.first()
                change(point.position.x / size.width)
                point.consume()
            } while (point.pressed)
        }
    }.semantics(mergeDescendants = true) {
        contentDescription = "Comparison divider"
        stateDescription = "${(split * 100).roundToInt()}% showing Then"
        progressBarRangeInfo = ProgressBarRangeInfo(split, 0f..1f, 99)
        setProgress { change(it); true }
        customActions = listOf(
            CustomAccessibilityAction("Show more Then") { change(split + .1f); true },
            CustomAccessibilityAction("Show more Now") { change(split - .1f); true })
    }) {
        Image(now, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
        Image(then, null, Modifier.fillMaxSize().drawWithContent {
            clipRect(right = size.width * split) { this@drawWithContent.drawContent() }
        }, contentScale = ContentScale.Fit)
        Canvas(Modifier.fillMaxSize()) {
            val x = size.width * split
            val y = size.height / 2
            drawLine(Amber, Offset(x, 0f), Offset(x, size.height), 2.dp.toPx())
            val radius = minOf(14.dp.toPx(), size.width / 2)
            val handle = x.coerceIn(radius, size.width - radius)
            drawCircle(Amber, radius, Offset(handle, y))
            for (direction in listOf(-1, 1)) {
                val tip = Offset(handle + direction * radius * .53f, y)
                drawLine(Ink, tip, Offset(handle + direction * radius * .18f, y - radius * .34f), 2.dp.toPx())
                drawLine(Ink, tip, Offset(handle + direction * radius * .18f, y + radius * .34f), 2.dp.toPx())
            }
        }
        if (split > .10f) Label("Then", Modifier.align(Alignment.TopStart))
        if (split < .90f) Label("Now", Modifier.align(Alignment.TopEnd))
    }
}

@Composable
private fun Label(text: String, modifier: Modifier) {
    Text(text, modifier.padding(10.dp).background(Ink.copy(.9f), CircleShape)
        .padding(horizontal = 12.dp, vertical = 5.dp), color = Paper,
        fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
}
