use serde::de::DeserializeOwned;
use tauri::{plugin::PluginApi, AppHandle, Runtime};

use crate::models::*;

pub fn init<R: Runtime, C: DeserializeOwned>(
  app: &AppHandle<R>,
  _api: PluginApi<R, C>,
) -> crate::Result<Ytdlp<R>> {
  Ok(Ytdlp(app.clone()))
}

/// Access to the ytdlp APIs.
pub struct Ytdlp<R: Runtime>(AppHandle<R>);

impl<R: Runtime> Ytdlp<R> {
  pub fn ping(&self, payload: PingRequest) -> crate::Result<PingResponse> {
    Ok(PingResponse {
      value: payload.value,
    })
  }
}
