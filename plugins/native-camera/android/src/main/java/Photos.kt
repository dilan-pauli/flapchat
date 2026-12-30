package viewonce.camera

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import androidx.camera.core.ImageProxy
import java.io.ByteArrayOutputStream
import kotlin.math.min

internal const val MAX_WIDTH = 1080
internal const val MAX_HEIGHT = 1920
private const val JPEG_QUALITY = 88

/**
 * Turns a raw capture into exactly what the preview showed: cropped to the shared viewport,
 * upright, mirrored for the front camera, and no larger than we ever send.
 */
internal fun ImageProxy.toPreviewBitmap(mirrored: Boolean): Bitmap {
    val source = toBitmap()
    val crop = Rect(cropRect)
    if (!crop.intersect(0, 0, source.width, source.height)) {
        crop.set(0, 0, source.width, source.height)
    }

    val degrees = imageInfo.rotationDegrees
    val sideways = degrees % 180 != 0
    val width = if (sideways) crop.height() else crop.width()
    val height = if (sideways) crop.width() else crop.height()
    val scale = min(1f, min(MAX_WIDTH / width.toFloat(), MAX_HEIGHT / height.toFloat()))

    val transform = Matrix().apply {
        postRotate(degrees.toFloat())
        postScale(if (mirrored) -scale else scale, scale)
    }
    return Bitmap.createBitmap(source, crop.left, crop.top, crop.width(), crop.height(), transform, true)
}

/** Draws the caption across the full width of the photo and encodes the result. */
internal fun burnIn(photo: Bitmap, captionPng: ByteArray?, top: Float): ByteArray {
    val output = if (captionPng == null) {
        photo
    } else {
        val caption = requireNotNull(BitmapFactory.decodeByteArray(captionPng, 0, captionPng.size)) {
            "caption image could not be read"
        }
        // The original may still be on screen, so never draw on it directly.
        photo.copy(Bitmap.Config.ARGB_8888, true).also { copy ->
            val scale = copy.width / caption.width.toFloat()
            val y = top * copy.height
            Canvas(copy).drawBitmap(
                caption,
                null,
                RectF(0f, y, copy.width.toFloat(), y + caption.height * scale),
                Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG),
            )
        }
    }
    // Encoding from pixels means no EXIF, so no location or device details leave the phone.
    return ByteArrayOutputStream(512 * 1024).use { stream ->
        output.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, stream)
        stream.toByteArray()
    }
}
