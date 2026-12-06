//! Mara Sync's Android side of syncing on the home network (plan 0020).
//!
//! Android 17 blocks connections to the local network for apps that target it unless the
//! user allows "Nearby devices" (`ACCESS_LOCAL_NETWORK`); without it they fail silently.
//! That covers a sync server on the home network as well as nearby devices. On other
//! platforms, and on older Android, access is always allowed.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Runtime};

#[cfg(target_os = "android")]
struct Nearby<R: Runtime>(tauri::plugin::PluginHandle<R>);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("mara-nearby")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                let handle = _api.register_android_plugin("org.mara.nearby", "NearbyPlugin")?;
                _app.manage(Nearby(handle));
            }
            Ok(())
        })
        .build()
}

/// Whether this app may reach the local network; with `ask`, asks the user first if
/// Android would let it. Blocks while the question is shown: call it off the main thread.
pub fn local_network<R: Runtime, M: Manager<R>>(app: &M, ask: bool) -> bool {
    #[cfg(target_os = "android")]
    {
        let Some(n) = app.try_state::<Nearby<R>>() else {
            return true;
        };
        let state = |cmd: &str, args: serde_json::Value| {
            n.0.run_mobile_plugin::<std::collections::HashMap<String, String>>(cmd, args)
                .ok()
                .and_then(|m| m.get("localNetwork").cloned())
                .unwrap_or_default()
        };
        let now = state("checkPermissions", serde_json::json!({}));
        if now == "granted" || !ask || now == "denied" {
            return now == "granted";
        }
        state(
            "requestPermissions",
            serde_json::json!({ "permissions": ["localNetwork"] }),
        ) == "granted"
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, ask);
        true
    }
}

/// Start or stop "Keep syncing in the background" (Android's foreground service; asks for
/// notifications first). Blocks while asking: call it off the main thread. No-op elsewhere.
pub fn set_background<R: Runtime, M: Manager<R>>(app: &M, on: bool) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let Some(n) = app.try_state::<Nearby<R>>() else {
            return Err("background sync isn't available".into());
        };
        n.0.run_mobile_plugin::<serde_json::Value>("setBackground", serde_json::json!({ "on": on }))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, on);
        Ok(())
    }
}
