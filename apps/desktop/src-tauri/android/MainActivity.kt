package com.nexonictechnologies.ai

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.speech.tts.TextToSpeech
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.util.Locale

class MainActivity : TauriActivity() {
  private var speechRecognizer: SpeechRecognizer? = null
  private var tts: TextToSpeech? = null
  private var webViewRef: WebView? = null
  @Volatile private var ttsReady = false

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    tts = TextToSpeech(this) { status ->
      ttsReady = (status == TextToSpeech.SUCCESS)
    }
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webViewRef = webView
    webView.addJavascriptInterface(NexoAndroidVoiceBridge(), "NexoAndroidVoice")
  }

  private fun emitVoiceEvent(payload: JSONObject) {
    val wv = webViewRef ?: return
    val escaped = JSONObject.quote(payload.toString())
    wv.post {
      wv.evaluateJavascript(
        "window.dispatchEvent(new CustomEvent('nexo-android-voice', { detail: JSON.parse($escaped) }));",
        null,
      )
    }
  }

  private fun ensureMicPermission(): Boolean {
    val granted = ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) ==
      PackageManager.PERMISSION_GRANTED
    if (!granted) {
      ActivityCompat.requestPermissions(this, arrayOf(Manifest.permission.RECORD_AUDIO), 4101)
    }
    return granted
  }

  inner class NexoAndroidVoiceBridge {
    @JavascriptInterface
    fun isAvailable(): Boolean = SpeechRecognizer.isRecognitionAvailable(this@MainActivity)

    @JavascriptInterface
    fun startListening(localeTag: String) {
      runOnUiThread {
        if (!ensureMicPermission()) {
          emitVoiceEvent(JSONObject().apply {
            put("type", "error")
            put("message", "Grant Microphone access when Android prompts to talk to Nexo.")
          })
          emitVoiceEvent(JSONObject().apply { put("type", "end") })
          return@runOnUiThread
        }
        val recognizer = speechRecognizer ?: SpeechRecognizer.createSpeechRecognizer(this@MainActivity).also {
          speechRecognizer = it
        }
        recognizer.setRecognitionListener(object : RecognitionListener {
          override fun onReadyForSpeech(params: Bundle?) {
            emitVoiceEvent(JSONObject().apply {
              put("type", "ready")
              put("locale", localeTag)
            })
          }
          override fun onBeginningOfSpeech() {}
          override fun onRmsChanged(rmsdB: Float) {
            val norm = ((rmsdB + 2f) / 12f).coerceIn(0f, 1f)
            emitVoiceEvent(JSONObject().apply {
              put("type", "level")
              put("value", norm)
            })
          }
          override fun onBufferReceived(buffer: ByteArray?) {}
          override fun onEndOfSpeech() {}
          override fun onError(error: Int) {
            emitVoiceEvent(JSONObject().apply {
              put("type", "error")
              put("message", "Android speech recognition error ($error)")
            })
            emitVoiceEvent(JSONObject().apply { put("type", "end") })
          }
          override fun onResults(results: Bundle?) {
            val txt = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull() ?: ""
            if (txt.isNotBlank()) {
              emitVoiceEvent(JSONObject().apply {
                put("type", "final")
                put("text", txt)
              })
            }
            emitVoiceEvent(JSONObject().apply { put("type", "end") })
          }
          override fun onPartialResults(partialResults: Bundle?) {
            val txt = partialResults?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull() ?: ""
            if (txt.isNotBlank()) {
              emitVoiceEvent(JSONObject().apply {
                put("type", "partial")
                put("text", txt)
              })
            }
          }
          override fun onEvent(eventType: Int, params: Bundle?) {}
        })
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
          putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
          putExtra(RecognizerIntent.EXTRA_LANGUAGE, localeTag)
          putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        }
        recognizer.startListening(intent)
      }
    }

    @JavascriptInterface
    fun stopListening() {
      runOnUiThread { speechRecognizer?.stopListening() }
    }

    @JavascriptInterface
    fun cancelListening() {
      runOnUiThread {
        speechRecognizer?.cancel()
        emitVoiceEvent(JSONObject().apply { put("type", "end") })
      }
    }

    @JavascriptInterface
    fun speakText(text: String, localeTag: String) {
      if (!ttsReady) return
      val loc = Locale.forLanguageTag(localeTag.replace('_', '-'))
      tts?.language = loc
      tts?.speak(text, TextToSpeech.QUEUE_ADD, null, "nexo-${System.currentTimeMillis()}")
    }
  }

  override fun onDestroy() {
    speechRecognizer?.destroy()
    tts?.stop()
    tts?.shutdown()
    super.onDestroy()
  }
}
