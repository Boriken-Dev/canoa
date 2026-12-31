package dev.boriken.caneycheck

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import io.flutter.plugin.common.StandardMessageCodec
import io.flutter.plugin.platform.PlatformView
import io.flutter.plugin.platform.PlatformViewFactory

private const val TAG = "caneycheck"

/** The stand-in player: its position runs on whether or not a view shows it, and it counts what the views did. */
object Player {
    private val start = SystemClock.uptimeMillis()
    val frame: Long get() = (SystemClock.uptimeMillis() - start) * 60 / 1000
    var made = 0
    var disposed = 0
    var surfaces = 0
    var lost = 0
    fun counts() = "made=$made disposed=$disposed surfacesMade=$surfaces surfacesLost=$lost"
}

/** A view over a surface a thread draws on: a border at its edges, a moving bar and the player's frame. */
class CounterView(context: Context, private val number: Int) : SurfaceView(context), SurfaceHolder.Callback {
    @Volatile private var running = false
    private var thread: Thread? = null
    private var lostAt = 0L

    init {
        holder.addCallback(this)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        Log.i(TAG, "view $number attached")
    }

    override fun onDetachedFromWindow() {
        Log.i(TAG, "view $number detached")
        super.onDetachedFromWindow()
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        Player.surfaces++
        Log.i(TAG, "view $number surface created")
        running = true
        thread = Thread { draw(holder) }.also { it.start() }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        Log.i(TAG, "view $number surface ${width}x$height")
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        running = false
        thread?.join()
        Player.lost++
        lostAt = SystemClock.uptimeMillis()
        Log.i(TAG, "view $number surface destroyed")
    }

    private fun draw(holder: SurfaceHolder) {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        var first = true
        while (running) {
            val canvas: Canvas? = holder.lockCanvas()
            if (canvas != null) {
                try {
                    paint(canvas, paint)
                } finally {
                    holder.unlockCanvasAndPost(canvas)
                }
                if (first) Log.i(TAG, "view $number first frame at player frame ${Player.frame}")
                first = false
            }
            Thread.sleep(16)
        }
    }

    private fun paint(canvas: Canvas, paint: Paint) {
        val wide = canvas.width.toFloat()
        val high = canvas.height.toFloat()
        canvas.drawColor(Color.rgb(20, 30, 110))
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 24f
        paint.color = Color.GREEN
        canvas.drawRect(0f, 0f, wide, high, paint)
        paint.strokeWidth = 6f
        canvas.drawLine(0f, 0f, wide, high, paint)
        canvas.drawLine(0f, high, wide, 0f, paint)
        paint.style = Paint.Style.FILL
        paint.color = Color.YELLOW
        val at = (Player.frame * 6 % wide.toLong()).toFloat()
        canvas.drawRect(at, high * 0.7f, at + 30f, high * 0.9f, paint)
        paint.color = Color.WHITE
        paint.textSize = high / 7
        canvas.drawText("view $number  frame ${Player.frame}", wide * 0.08f, high * 0.45f, paint)
    }
}

private class CounterFactory : PlatformViewFactory(StandardMessageCodec.INSTANCE) {
    override fun create(context: Context, viewId: Int, args: Any?): PlatformView {
        val number = ++Player.made
        Log.i(TAG, "view $number made (platform view $viewId)")
        val view = CounterView(context, number)
        return object : PlatformView {
            override fun getView(): View = view
            override fun dispose() {
                Player.disposed++
                Log.i(TAG, "view $number disposed")
            }
        }
    }
}

class MainActivity : FlutterActivity() {
    private var channel: MethodChannel? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        flutterEngine.platformViewsController.registry.registerViewFactory("counter", CounterFactory())
        channel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "lab").apply {
            setMethodCallHandler { call, result ->
                if (call.method == "counts") result.success(Player.counts()) else result.notImplemented()
            }
        }
    }

    // The system gives a media key to the app that last played a sound: this plays none that is heard.
    private var silence: AudioTrack? = null

    // `am broadcast -a dev.boriken.caneycheck.CMD --es cmd NAME` asks for one thing of the lab's. A broadcast leaves
    // the activity as it is: a second `am start` would pause and resume it.
    private val commands = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (val command = intent.getStringExtra("cmd")) {
                null -> {}
                "silence:on" -> silence = Silence.started()
                "silence:off" -> silence = silence?.let { it.release(); null }
                else -> channel?.invokeMethod("cmd", command)
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val filter = IntentFilter("dev.boriken.caneycheck.CMD")
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(commands, filter, Context.RECEIVER_EXPORTED)
        } else {
            registerReceiver(commands, filter)
        }
        Log.i(TAG, "activity created")
    }

    override fun onPause() {
        Log.i(TAG, "activity paused")
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        Log.i(TAG, "activity resumed")
    }

    override fun onDestroy() {
        Log.i(TAG, "activity destroyed, finishing=$isFinishing")
        unregisterReceiver(commands)
        super.onDestroy()
    }
}

/** A second of zeros, played again and again. */
private object Silence {
    fun started(): AudioTrack {
        val frames = 48000
        val track = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build(),
            )
            .setAudioFormat(
                AudioFormat.Builder().setSampleRate(frames).setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build(),
            )
            .setTransferMode(AudioTrack.MODE_STATIC)
            .setBufferSizeInBytes(frames * 2)
            .build()
        track.write(ShortArray(frames), 0, frames)
        track.setLoopPoints(0, frames, -1)
        track.play()
        return track
    }
}
