package dev.samespot

import android.Manifest
import android.content.pm.ActivityInfo
import android.graphics.BitmapFactory
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.UiDevice
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class FlowTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    private fun snapshot(name: String) {
        val dir = InstrumentationRegistry.getArguments().getString("additionalTestOutputDir") ?: return
        val screenshot = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot() ?: return
        java.io.File(dir, "$name.png").outputStream().use {
            screenshot.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
        }
        screenshot.recycle()
    }

    private fun tap(text: String) {
        ui.waitUntil(15000) { ui.onAllNodesWithText(text).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty() }
        ui.onNodeWithText(text).performClick()
    }

    @Test fun sampleWipeRotationRecreationAndSharesheet() {
        tap("Try the sample")
        fun wipe() = ui.onNodeWithContentDescription("Comparison divider")
        ui.waitUntil(15000) { ui.onAllNodesWithContentDescription("Comparison divider").fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty() }
        snapshot("compare")
        for (value in listOf(0f, 1f, .37f)) {
            wipe().performSemanticsAction(SemanticsActions.SetProgress) { it(value) }
            wipe().assert(SemanticsMatcher.expectValue(androidx.compose.ui.semantics.SemanticsProperties.StateDescription,
                "${(value * 100).toInt()}% showing Then"))
        }
        ui.activityRule.scenario.onActivity { it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE }
        ui.activityRule.scenario.recreate()
        ui.waitUntil(15000) { ui.onAllNodesWithContentDescription("Comparison divider").fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty() }
        wipe().assert(SemanticsMatcher.expectValue(androidx.compose.ui.semantics.SemanticsProperties.StateDescription, "37% showing Then"))
        snapshot("landscape")
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        var shared: android.content.Intent? = null
        val monitor = object : android.app.Instrumentation.ActivityMonitor() {
            @Suppress("DEPRECATION")
            override fun onStartActivity(intent: android.content.Intent): android.app.Instrumentation.ActivityResult? {
                if (intent.action == android.content.Intent.ACTION_CHOOSER) {
                    shared = intent.getParcelableExtra(android.content.Intent.EXTRA_INTENT)
                }
                return null
            }
        }
        instrumentation.addMonitor(monitor)
        tap("Share pair")

        val device = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())
        ui.waitUntil(15000) { device.currentPackageName != "dev.samespot" }
        device.pressBack()
        ui.waitUntil(10000) { device.currentPackageName == "dev.samespot" }
        wipe().assertExists()
        instrumentation.removeMonitor(monitor)
        val send = requireNotNull(shared)
        val receiver = android.content.ComponentName(instrumentation.context.packageName, ShareReader::class.java.name)
        ui.activityRule.scenario.onActivity { it.startActivity(android.content.Intent(send).setComponent(receiver)) }
        assertTrue(device.wait(androidx.test.uiautomator.Until.hasObject(
            androidx.test.uiautomator.By.textStartsWith("Received JPEG ")), 10000))
        device.pressBack()
        ui.activityRule.scenario.onActivity { it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
    }

    @Test fun systemPhotoPickerCancelAndSelect() {
        val device = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val resolver = context.contentResolver
        val image = android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val values = android.content.ContentValues().apply {
            put(android.provider.MediaStore.Images.Media.DISPLAY_NAME, "Same Spot picker fixture.jpg")
            put(android.provider.MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
        }
        // API 29+ lets this test publish its own fixture without storage permissions.
        org.junit.Assume.assumeTrue(android.os.Build.VERSION.SDK_INT >= 29)
        val uri = requireNotNull(resolver.insert(image, values))
        try {
            requireNotNull(resolver.openOutputStream(uri)).use { out ->
                context.assets.open("valencia-now.jpg").use { it.copyTo(out) }
            }
            tap("Choose a photo")
            assertTrue(device.wait(androidx.test.uiautomator.Until.hasObject(
                androidx.test.uiautomator.By.desc("Media grid")), 10000))
            device.pressBack()
            ui.waitUntil(10000) { device.currentPackageName == context.packageName }
            tap("Choose a photo")
            val thumb = device.wait(androidx.test.uiautomator.Until.findObject(
                androidx.test.uiautomator.By.descStartsWith("Photo taken on")), 12000)
            assertNotNull("System photo picker thumbnail", thumb)
            thumb.click()
            device.wait(androidx.test.uiautomator.Until.findObject(androidx.test.uiautomator.By.text("Done")), 2500)?.click()
            ui.waitUntil(15000) { Album(context).read().draft != null && device.currentPackageName == context.packageName }
            val album = Album(context)
            val ref = requireNotNull(album.read().draft)
            assertEquals(Photos.size(album.file(album.sample.now)), Photos.size(album.file(ref)))
        } finally { resolver.delete(uri, null, null) }
    }

    @Test fun emulatorCameraCaptureRetakeAndResume() {
        val instrument = InstrumentationRegistry.getInstrumentation()
        instrument.uiAutomation.grantRuntimePermission("dev.samespot", Manifest.permission.CAMERA)
        ui.onNodeWithText("Choose a photo").assertExists()
        ui.waitUntil(15000) { ui.onAllNodesWithContentDescription("Valencia street corner").fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty() }
        ui.waitForIdle()
        snapshot("start")
        tap("Try the sample")
        tap("Use this reference")
        val shutter = ui.onNodeWithContentDescription("Take photo")
        fun take(opacity: Float) {
            ui.waitUntil(30000) {
                runCatching { shutter.assertIsEnabled() }.isSuccess
            }
            ui.onNodeWithContentDescription("Reference opacity").performSemanticsAction(SemanticsActions.SetProgress) { it(opacity) }
            ui.waitForIdle()
            if (opacity == 0f) snapshot("align")
            shutter.performClick()
            ui.waitUntil(30000) { ui.onAllNodesWithText("Retake").fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty() }
        }
        take(0f)
        val album = Album(ui.activity)
        val first = album.read().completed!!
        tap("Retake")
        ui.onNodeWithContentDescription("Back").performClick()
        assertEquals(first, album.read().completed)
        tap("Retake")
        take(1f)
        val second = album.read().completed!!
        assertNotEquals(first.now, second.now)
        val a = Photos.size(album.file(second.then))
        val b = Photos.size(album.file(second.now))
        assertEquals(a.aspect.toDouble(), b.aspect.toDouble(), .005)
        val image = BitmapFactory.decodeFile(album.file(second.now).path)
        assertTrue(image.width > 100)
        image.recycle()
        ui.onNodeWithContentDescription("Back").performClick()
        tap("Resume comparison")
        ui.onNodeWithText("Retake").assertExists()
    }
}
