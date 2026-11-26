package dev.samespot

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.net.Uri
import androidx.exifinterface.media.ExifInterface
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

data class PhotoSize(val width: Int, val height: Int) {
    val aspect: Float get() = width.toFloat() / height
    val longest: Int get() = max(width, height)

    fun fit(limit: Int): PhotoSize {
        val scale = min(1.0, limit.toDouble() / longest)
        return PhotoSize(max(1, (width * scale).roundToInt()), max(1, (height * scale).roundToInt()))
    }
}

object Photos {
    private fun rotation(file: File): ExifInterface? =
        try { ExifInterface(file) } catch (_: IOException) { null }

    private fun rawSize(file: File): PhotoSize {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) throw IOException("Unreadable photo")
        return PhotoSize(bounds.outWidth, bounds.outHeight)
    }

    fun size(file: File): PhotoSize {
        val raw = rawSize(file)
        return if ((rotation(file)?.rotationDegrees ?: 0) % 180 == 0) raw
            else PhotoSize(raw.height, raw.width)
    }

    // ExifInterface defines orientation as a horizontal flip followed by clockwise rotation.
    fun decode(file: File, limit: Int): Bitmap {
        val raw = rawSize(file)
        var sample = 1
        while (raw.longest / (sample * 2) >= limit) sample *= 2
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        val bitmap = BitmapFactory.decodeFile(file.path, options) ?: throw IOException("Unreadable pixels")
        val exif = rotation(file)
        val matrix = Matrix()
        if (exif?.isFlipped == true) matrix.setScale(-1f, 1f)
        matrix.postRotate((exif?.rotationDegrees ?: 0).toFloat())
        val scale = min(1f, limit.toFloat() / max(bitmap.width, bitmap.height))
        matrix.postScale(scale, scale)
        if (matrix.isIdentity) return bitmap
        return Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true)
            .also { if (it !== bitmap) bitmap.recycle() }
    }
}

data class PairFiles(val then: String, val now: String)
data class Library(val draft: String?, val completed: PairFiles?, val opacity: Float,
                   val completedOpacity: Float, val divider: Float)

class Album(private val context: Context) {
    private val prefs = context.getSharedPreferences("album", Context.MODE_PRIVATE)
    private val dir = File(context.filesDir, "photos").apply { mkdirs() }
    val sample = PairFiles("valencia-then.jpg", "valencia-now.jpg")
    fun file(name: String) = File(dir, name)
    fun newFile() = file(UUID.randomUUID().toString() + ".jpg")

    fun prepare() {
        for (name in listOf(sample.then, sample.now)) {
            if (!file(name).isFile) {
                val temp = File(dir, "$name.tmp")
                context.assets.open(name).use { input -> temp.outputStream().use { input.copyTo(it) } }
                if (!temp.renameTo(file(name))) throw IOException("Could not prepare sample")
            }
        }
        prune()
    }

    fun read(): Library {
        val ref = prefs.getString("then", null)
        val capture = prefs.getString("now", null)
        val pair = if (ref != null && capture != null && file(ref).isFile && file(capture).isFile)
            PairFiles(ref, capture) else null
        return Library(prefs.getString("draft", null)?.takeIf { file(it).isFile }, pair,
            prefs.getFloat("opacity", .5f), prefs.getFloat("completedOpacity", .5f),
            prefs.getFloat("divider", .5f))
    }

    private fun prune() {
        val state = read()
        val keep = setOf(sample.then, sample.now, state.draft, state.completed?.then, state.completed?.now)
        dir.listFiles()?.filter { it.name !in keep }?.forEach { it.delete() }
    }

    fun import(uri: Uri): String {
        val output = newFile()
        try {
            val input = context.contentResolver.openInputStream(uri) ?: throw IOException("Missing photo")
            input.use { src -> output.outputStream().use { dst -> src.copyTo(dst) } }
            Photos.decode(output, 256).recycle()
            begin(output.name, .5f)
            return output.name
        } catch (error: Exception) {
            output.delete()
            throw error
        }
    }

    fun begin(ref: String, opacity: Float) {
        check(prefs.edit().putString("draft", ref).putFloat("opacity", opacity).commit())
        prune()
    }

    fun opacity(value: Float) = prefs.edit().putFloat("opacity", value).apply()
    fun divider(value: Float) = prefs.edit().putFloat("divider", value).apply()

    fun complete(ref: String, capture: File) {
        check(read().draft == ref)
        Photos.decode(file(ref), 128).recycle()
        Photos.decode(capture, 256).recycle()
        check(prefs.edit().putString("then", ref).putString("now", capture.name)
            .putFloat("completedOpacity", read().opacity).remove("draft").putFloat("divider", .5f).commit())
        prune()
    }

    fun export(pair: PairFiles): File {
        val thenFile = file(pair.then)
        val nowFile = file(pair.now)
        val first = Photos.size(thenFile)
        val second = Photos.size(nowFile)
        val frame = first.fit(minOf(2048, first.longest, second.longest))
        val caption = max(8, (frame.longest * 0.045f).roundToInt())
        val bitmap = Bitmap.createBitmap(frame.width * 2, frame.height + caption, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(Color.rgb(28, 27, 24))
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        val directory = File(context.cacheDir, "shares").apply { mkdirs() }
        val output = File(directory, "Same-Spot-${UUID.randomUUID()}.jpg")
        try {
            for ((index, source) in listOf(thenFile, nowFile).withIndex()) {
                val left = index * frame.width
                val image = Photos.decode(source, frame.longest)
                try {
                    val scale = min(frame.width.toFloat() / image.width, frame.height.toFloat() / image.height)
                    val width = image.width * scale
                    val height = image.height * scale
                    val x = left + (frame.width - width) / 2
                    val y = (frame.height - height) / 2
                    canvas.drawBitmap(image, null, RectF(x, y, x + width, y + height), paint)
                } finally { image.recycle() }
                paint.color = Color.WHITE
                paint.typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                paint.textSize = min(caption * .58f, frame.width * .35f)
                canvas.drawText(if (index == 0) "Then" else "Now", left + caption * .2f,
                    frame.height + caption * .70f, paint)
            }
            output.outputStream().use { check(bitmap.compress(Bitmap.CompressFormat.JPEG, 94, it)) }
            val cutoff = System.currentTimeMillis() - 7 * 24 * 60 * 60 * 1000L
            directory.listFiles()?.filter { it.lastModified() < cutoff }?.forEach { it.delete() }
            return output
        } catch (error: Exception) {
            output.delete()
            throw error
        } finally { bitmap.recycle() }
    }
}
