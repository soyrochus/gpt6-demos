package dev.samespot

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.net.Uri
import androidx.exifinterface.media.ExifInterface
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

@RunWith(AndroidJUnit4::class)
class PhotoContractTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val colors = listOf(Color.RED, Color.GREEN, Color.BLUE, Color.YELLOW)

    private fun fixture(width: Int, height: Int, png: Boolean = false): File {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = android.graphics.Canvas(bitmap)
        val paint = android.graphics.Paint()
        for (i in 0..3) {
            paint.color = colors[i]
            val x = (i % 2) * width / 2f
            val y = (i / 2) * height / 2f
            canvas.drawRect(x, y, x + width / 2f, y + height / 2f, paint)
        }
        val file = File.createTempFile("fixture", if (png) ".png" else ".jpg", context.cacheDir)
        file.outputStream().use { bitmap.compress(if (png) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG, 96, it) }
        bitmap.recycle()
        return file
    }

    private fun nearest(color: Int) = colors.indices.minBy { i ->
        val c = colors[i]
        kotlin.math.abs(Color.red(c) - Color.red(color)) + kotlin.math.abs(Color.green(c) - Color.green(color)) +
            kotlin.math.abs(Color.blue(c) - Color.blue(color))
    }

    @Test fun allExifOrientationsPreserveCornerIdentity() {
        val expected = listOf("0123", "1032", "3210", "2301", "0213", "2031", "3120", "1302")
        for (tag in 1..8) {
            val file = fixture(120, 80)
            ExifInterface(file).apply {
                setAttribute(ExifInterface.TAG_ORIENTATION, tag.toString())
                saveAttributes()
            }
            val pixels = Photos.decode(file, 300)
            assertEquals(if (tag <= 4) PhotoSize(120, 80) else PhotoSize(80, 120), Photos.size(file))
            val corners = (0..3).joinToString("") { i ->
                val x = pixels.width * (1 + 2 * (i % 2)) / 4
                val y = pixels.height * (1 + 2 * (i / 2)) / 4
                nearest(pixels.getPixel(x, y)).toString()
            }
            assertEquals("EXIF $tag", expected[tag - 1], corners)
            pixels.recycle()
            file.delete()
        }
    }

    @Test fun importExportAndFailedReplacementPreserveCompletePair() {
        val album = Album(context)
        album.prepare()
        val original = fixture(240, 120)
        ExifInterface(original).apply { setLatLong(39.4, -0.4); saveAttributes() }
        val ref = album.import(Uri.fromFile(original))
        val still = album.newFile()
        fixture(480, 240, png = true).copyTo(still, overwrite = true)
        album.complete(ref, still)
        val pair = album.read().completed!!
        val output = album.export(pair)
        val bmp = BitmapFactory.decodeFile(output.path)
        assertEquals(480, bmp.width)
        assertTrue(bmp.height > 120)
        for (panel in 0..1) for (i in 0..3) {
            assertEquals(i, nearest(bmp.getPixel(panel * 240 + (1 + 2 * (i % 2)) * 60, (1 + 2 * (i / 2)) * 30)))
        }
        assertNull(ExifInterface(output).latLong)
        bmp.recycle()
        val another = album.import(Uri.fromFile(fixture(100, 100, png = true)))
        val broken = album.newFile().apply { writeText("bad pixels") }
        assertThrows(Exception::class.java) { album.complete(another, broken) }
        assertThrows(Exception::class.java) { album.import(Uri.fromFile(broken)) }
        assertEquals(pair, Album(context).read().completed)
        assertEquals(another, Album(context).read().draft)
        assertTrue(album.file(pair.now).canRead())
        assertEquals(PhotoSize(2048, 1024), PhotoSize(6000, 3000).fit(2048))
    }
}
