package org.mara.nearby

import android.app.Activity
import android.content.Context
import android.net.wifi.WifiManager
import android.os.Build
import android.webkit.WebView
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/** Android 17 (API 37) added the local-network permission; before it, access is implied. */
private const val LOCAL_NETWORK_SINCE = 37
/** Android 13 (API 33) made notifications a runtime permission. */
private const val NOTIFICATIONS_SINCE = 33

@InvokeArg
class BackgroundArgs {
    var on: Boolean = false
}

@TauriPlugin(
    permissions = [
        Permission(strings = ["android.permission.ACCESS_LOCAL_NETWORK"], alias = "localNetwork"),
        Permission(strings = ["android.permission.POST_NOTIFICATIONS"], alias = "notifications")
    ]
)
class NearbyPlugin(private val activity: Activity) : Plugin(activity) {
    private val implied = Build.VERSION.SDK_INT < LOCAL_NETWORK_SINCE
    private var multicast: WifiManager.MulticastLock? = null

    /** mDNS needs multicast packets, which Android drops unless an app holds this lock.
     *  Held for as long as the app runs (the sync build only). */
    override fun load(webView: WebView) {
        val wifi = activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager?
        multicast = wifi?.createMulticastLock("mara-nearby")?.apply {
            setReferenceCounted(false)
            acquire()
        }
    }

    override fun getPermissionStates(): Map<String, PermissionState> {
        val states = super.getPermissionStates().toMutableMap()
        if (implied) states["localNetwork"] = PermissionState.GRANTED
        if (Build.VERSION.SDK_INT < NOTIFICATIONS_SINCE) states["notifications"] = PermissionState.GRANTED
        return states
    }

    @Command
    override fun requestPermissions(invoke: Invoke) {
        if (!implied) return super.requestPermissions(invoke)
        val result = JSObject()
        result.put("localNetwork", PermissionState.GRANTED.toString())
        invoke.resolve(result)
    }

    /** Start or stop the background service. Turning it on asks for notifications first
     *  (Android 13+); without them the service still runs, its notification just stays hidden. */
    @Command
    fun setBackground(invoke: Invoke) {
        val args = invoke.parseArgs(BackgroundArgs::class.java)
        if (!args.on) {
            SyncService.stop(activity)
            invoke.resolve()
            return
        }
        if (getPermissionState("notifications") == PermissionState.GRANTED) {
            startService(invoke)
        } else {
            requestPermissionForAlias("notifications", invoke, "notificationsAnswered")
        }
    }

    @PermissionCallback
    private fun notificationsAnswered(invoke: Invoke) = startService(invoke)

    private fun startService(invoke: Invoke) {
        try {
            SyncService.start(activity)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("Android didn't allow background sync: ${e.message}")
        }
    }
}
