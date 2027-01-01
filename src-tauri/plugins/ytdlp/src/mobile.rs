use serde::de::DeserializeOwned;
use tauri::{
  plugin::{PluginApi, PluginHandle},
  AppHandle, Runtime,
};

use crate::models::*;

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_ytdlp);

// initializes the Kotlin or Swift plugin classes
pub fn init<R: Runtime, C: DeserializeOwned>(
  _app: &AppHandle<R>,
  api: PluginApi<R, C>,
) -> crate::Result<Ytdlp<R>> {
  #[cfg(target_os = "android")]
  let handle = api.register_android_plugin("com.supremedownloader.ytdlp", "YtdlpPlugin")?;
  #[cfg(target_os = "ios")]
  let handle = api.register_ios_plugin(init_plugin_ytdlp)?;
  Ok(Ytdlp(handle))
}

/// Access to the ytdlp APIs.
pub struct Ytdlp<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> Ytdlp<R> {
  pub fn download_location(&self) -> crate::Result<DownloadLocation> {
    self.0.run_mobile_plugin("getDownloadLocation", ()).map_err(Into::into)
  }

  pub fn select_download_location(&self) -> crate::Result<DownloadLocation> {
    self.0.run_mobile_plugin("selectDownloadLocation", ()).map_err(Into::into)
  }

  pub fn ping(&self, payload: PingRequest) -> crate::Result<PingResponse> {
    self
      .0
      .run_mobile_plugin("ping", payload)
      .map_err(Into::into)
  }

  pub fn download(&self, payload: DownloadRequest) -> crate::Result<()> {
    self.0.run_mobile_plugin("download", payload).map_err(Into::into)
  }

  pub fn update(&self) -> crate::Result<()> {
    self.0.run_mobile_plugin("update", ()).map_err(Into::into)
  }
}
