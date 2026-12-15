//! `/plugin/v1/realtime`: a plugin's live connection, authenticated with its
//! installation token. It receives the interactions of its commands and, with
//! `voice.speak`, joins the voice rooms of its server as a participant that
//! only sends audio.

use super::{features::Feature, Installation};
use crate::entities::plugin;
use crate::*;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Instant;
use tokio::time::{interval, timeout, Duration};

/// What a plugin may send over its connection.
#[derive(Deserialize)]
#[serde(tag = "type")]
enum PluginCommand {
    #[serde(rename = "ping")]
    Ping,
    /// Enters a voice room of the installation's server (not a private one).
    #[serde(rename = "voice.join", rename_all = "camelCase")]
    Join { channel_id: Uuid },
    #[serde(rename = "voice.leave")]
    Leave,
    /// WebRTC negotiation with another participant of the room.
    #[serde(rename = "voice.signal", rename_all = "camelCase")]
    Signal { peer_id: Uuid, data: Value },
}

pub(crate) async fn upgrade(
    State(state): State<AppState>,
    Extension(installation): Extension<Installation>,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    let plugin = plugin::Entity::find_by_id(installation.plugin)
        .one(&state.db)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    let view = crate::messages::plugin_author(&plugin);
    Ok(ws
        .max_message_size(64 * 1024)
        .max_frame_size(64 * 1024)
        .on_upgrade(move |socket| connected(state, installation, view, socket))
        .into_response())
}

/// `GET /plugin/v1/voice/config`: the ICE servers for the plugin's calls.
pub(crate) async fn ice_config(
    State(state): State<AppState>,
    Extension(installation): Extension<Installation>,
) -> ApiResult<Json<Value>> {
    installation.require(Feature::VoiceSpeak)?;
    let identity = UserView {
        id: installation.id,
        ..Default::default()
    };
    crate::realtime::ice_servers(&state, &identity).await
}

async fn command(
    state: &AppState,
    id: Uuid,
    installation: &Installation,
    command: PluginCommand,
) -> ApiResult<()> {
    match command {
        PluginCommand::Ping => state.realtime.pong(id),
        PluginCommand::Join { channel_id } => {
            installation.require(Feature::VoiceSpeak)?;
            let channel = channel::Entity::find_by_id(channel_id)
                .one(&state.db)
                .await?
                .ok_or_else(crate::privacy::not_found)?;
            if channel.server_id != Some(installation.server) {
                return Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "Este plugin não tem acesso a este canal.".into(),
                ));
            }
            // Private rooms don't exist for plugins.
            if channel.private {
                return Err(crate::privacy::not_found());
            }
            if channel.kind != "voice" {
                return Err(ApiError::bad("Escolha uma sala de voz."));
            }
            state.realtime.join_plugin(id, channel)?;
        }
        PluginCommand::Leave => state.realtime.leave_room(id),
        PluginCommand::Signal { peer_id, data } => {
            installation.require(Feature::VoiceSpeak)?;
            state.realtime.relay_signal(id, peer_id, data)?;
        }
    }
    Ok(())
}

/// Whether the installation still exists (it may have been removed while
/// the connection was open on another API instance).
async fn installed(state: &AppState, installation: &Installation) -> bool {
    use crate::entities::plugin_installation;
    matches!(
        plugin_installation::Entity::find_by_id(installation.id)
            .one(&state.db)
            .await,
        Ok(Some(_))
    )
}

async fn connected(state: AppState, installation: Installation, view: UserView, socket: WebSocket) {
    let id = Uuid::new_v4();
    let mut events = state.realtime.subscribe();
    let (mut sender, mut receiver) = socket.split();
    if !state.realtime.connect_plugin(id, view, installation.id) {
        let refused = json!({
            "type": "error", "operation": "connect",
            "message": "Esta instalação já tem conexões demais abertas."
        });
        let _ = sender.send(Message::Text(refused.to_string().into())).await;
        return;
    }
    let ready = json!({
        "type": "ready", "peerId": id, "installationId": installation.id,
        "serverId": installation.server, "features": installation.features
    });
    if sender
        .send(Message::Text(ready.to_string().into()))
        .await
        .is_err()
    {
        state.realtime.drop_connection(id);
        return;
    }
    let mut heartbeat = interval(Duration::from_secs(15));
    let mut last_seen = Instant::now();
    let mut window = Instant::now();
    let mut count = 0;
    loop {
        tokio::select! {
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        last_seen = Instant::now();
                        if window.elapsed().as_secs() >= 10 { window = Instant::now(); count = 0; }
                        count += 1;
                        if count > 300 { break; }
                        let value = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
                        let operation = value["type"].as_str().unwrap_or("unknown").chars().take(32).collect::<String>();
                        let result = match serde_json::from_value::<PluginCommand>(value) {
                            Ok(input) => command(&state, id, &installation, input).await,
                            Err(_) => Err(ApiError::bad("Evento inválido.")),
                        };
                        if let Err(error) = result {
                            let message = json!({ "type": "error", "operation": operation, "message": error.1 });
                            if sender.send(Message::Text(message.to_string().into())).await.is_err() { break; }
                        }
                    }
                    Some(Ok(Message::Pong(_))) => last_seen = Instant::now(),
                    Some(Ok(Message::Ping(data))) => {
                        if sender.send(Message::Pong(data)).await.is_err() { break; }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            event = events.recv() => {
                let event = match event {
                    Ok(event) => event,
                    // A slow plugin misses events rather than the API buffering them.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                if event.recipients.contains(&id) {
                    let result = timeout(Duration::from_secs(5), sender.send(Message::Text(event.payload.to_string().into()))).await;
                    if !matches!(result, Ok(Ok(()))) || event.close { break; }
                }
            }
            _ = heartbeat.tick() => {
                if last_seen.elapsed().as_secs() > 45 { break; }
                if !installed(&state, &installation).await {
                    let _ = sender.send(Message::Text(json!({ "type": "session.expired" }).to_string().into())).await;
                    break;
                }
                if sender.send(Message::Ping(Vec::new().into())).await.is_err() { break; }
            }
        }
    }
    state.realtime.drop_connection(id);
    let _ = timeout(Duration::from_secs(1), sender.close()).await;
}
