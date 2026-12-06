package org.mara.nearby

import android.app.Activity
import android.os.Build
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.Permission
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/** Android 17 (API 37) added the local-network permission; before it, access is implied. */
private const val LOCAL_NETWORK_SINCE = 37

@TauriPlugin(
    permissions = [
        Permission(strings = ["android.permission.ACCESS_LOCAL_NETWORK"], alias = "localNetwork")
    ]
)
class NearbyPlugin(activity: Activity) : Plugin(activity) {
    private val implied = Build.VERSION.SDK_INT < LOCAL_NETWORK_SINCE

    override fun getPermissionStates(): Map<String, PermissionState> =
        if (implied) mapOf("localNetwork" to PermissionState.GRANTED) else super.getPermissionStates()

    @Command
    override fun requestPermissions(invoke: Invoke) {
        if (!implied) return super.requestPermissions(invoke)
        val result = JSObject()
        result.put("localNetwork", PermissionState.GRANTED.toString())
        invoke.resolve(result)
    }
}
