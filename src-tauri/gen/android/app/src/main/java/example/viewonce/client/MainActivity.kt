package example.viewonce.client

import android.graphics.Color
import android.os.Bundle
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import viewonce.camera.CameraWarmup
import viewonce.platform.Native
import viewonce.platform.Screen

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    CameraWarmup.begin(this)
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
    )
    // Before Rust starts, because the first thing it does is go online.
    Native.start(this)
    super.onCreate(savedInstanceState)
  }

  override fun onStart() {
    super.onStart()
    Screen.shown(this)
  }

  override fun onStop() {
    Screen.hidden()
    super.onStop()
  }
}
