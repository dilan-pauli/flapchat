package example.viewonce.client

import android.graphics.Color
import android.os.Bundle
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import viewonce.camera.CameraWarmup
import viewonce.platform.Tls

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    CameraWarmup.begin(this)
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
    )
    // Before Rust starts, because the first thing it does is go online.
    System.loadLibrary("client_lib")
    Tls.init(applicationContext)
    super.onCreate(savedInstanceState)
  }
}
