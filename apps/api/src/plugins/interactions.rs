//! Commands: someone types `/tocar …` in a channel of a server where the
//! plugin is installed with `commands`; the API checks the options against
//! the manifest and delivers `interaction.create` to the plugin's live
//! connection, which answers in the channel with `POST
//! /plugin/v1/interactions/{id}/reply`.

use super::{features::Feature, granted, manifest::OptionType, stored_manifest, Installation};
use crate::entities::{plugin, plugin_installation};
use crate::messages::{self, Draft, MessageView, Sender};
use crate::profile::Language;
use crate::*;
use serde_json::{json, Map, Value};
use std::{collections::HashMap, sync::Mutex, time::Instant};

/// How long a plugin may answer an interaction.
const INTERACTION_TTL: std::time::Duration = std::time::Duration::from_secs(15 * 60);
/// Messages a plugin may send in answer to one interaction.
const MAX_REPLIES: u8 = 5;
/// Interactions kept at once; the oldest expired ones go first.
const MAX_INTERACTIONS: usize = 10_000;
/// Longest text of a `string` option without its own `maxLength`.
const MAX_OPTION_TEXT: usize = 4000;

/// A command waiting for its plugin's answers.
struct Pending {
    installation: Uuid,
    channel: Uuid,
    created: Instant,
    replies: u8,
}

/// Interactions plugins may still answer, by id.
#[derive(Default)]
pub(crate) struct Interactions(Mutex<HashMap<Uuid, Pending>>);

impl Interactions {
    fn insert(&self, id: Uuid, pending: Pending) {
        let mut all = self.0.lock().unwrap();
        if all.len() >= MAX_INTERACTIONS {
            all.retain(|_, p| p.created.elapsed() < INTERACTION_TTL);
        }
        all.insert(id, pending);
    }

    /// The channel to answer in, counting one more reply; `None` when the
    /// interaction is unknown, expired, of another installation or answered enough.
    fn reply(&self, id: Uuid, installation: Uuid) -> Option<Uuid> {
        let mut all = self.0.lock().unwrap();
        let pending = all.get_mut(&id)?;
        if pending.installation != installation
            || pending.created.elapsed() >= INTERACTION_TTL
            || pending.replies >= MAX_REPLIES
        {
            return None;
        }
        pending.replies += 1;
        Some(pending.channel)
    }
}

/// An option's value as the message field sends it.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum OptionValue {
    Bool(bool),
    Int(i64),
    Text(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RunCommand {
    plugin_id: Uuid,
    command: String,
    #[serde(default)]
    options: HashMap<String, OptionValue>,
    /// The language the app is shown in, so the plugin answers in it. The app
    /// sends it because a person who follows the system language has none saved.
    #[serde(default)]
    locale: Option<Language>,
}

/// A command as the message field offers it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommandView {
    plugin_id: Uuid,
    plugin: UserView,
    #[serde(flatten)]
    command: super::manifest::Command,
}

/// The installations of a server whose commands members may use.
async fn with_commands(
    state: &AppState,
    server: Uuid,
) -> ApiResult<
    Vec<(
        plugin_installation::Model,
        plugin::Model,
        super::manifest::PluginManifest,
    )>,
> {
    let installations = plugin_installation::Entity::find()
        .filter(plugin_installation::Column::ServerId.eq(server))
        .order_by_asc(plugin_installation::Column::CreatedAt)
        .all(&state.db)
        .await?;
    let plugins: HashMap<Uuid, plugin::Model> = plugin::Entity::find()
        .filter(plugin::Column::Id.is_in(installations.iter().map(|i| i.plugin_id)))
        .all(&state.db)
        .await?
        .into_iter()
        .map(|p| (p.id, p))
        .collect();
    let mut found = Vec::new();
    for installation in installations {
        let Some(plugin) = plugins.get(&installation.plugin_id) else {
            continue;
        };
        let manifest = stored_manifest(plugin)?;
        if granted(&installation, &manifest).contains(&Feature::Commands) {
            found.push((installation, plugin.clone(), manifest));
        }
    }
    Ok(found)
}

/// `GET /servers/{id}/commands`: the commands of the server's plugins.
pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<CommandView>>> {
    require_member(&state.db, id, user.id).await?;
    let mut views = Vec::new();
    for (_, plugin, manifest) in with_commands(&state, id).await? {
        let author = messages::plugin_author(&plugin);
        for command in manifest.features.commands.unwrap_or_default() {
            views.push(CommandView {
                plugin_id: plugin.id,
                plugin: author.clone(),
                command,
            });
        }
    }
    Ok(Json(views))
}

fn bad_option(name: &str, problem: &str) -> ApiError {
    ApiError::bad(&format!("A opção {name} {problem}"))
}

/// Checks the options against the command and turns the people and
/// channels they name into their views.
async fn resolve_options(
    state: &AppState,
    server: Uuid,
    user: Uuid,
    command: &super::manifest::Command,
    mut given: HashMap<String, OptionValue>,
) -> ApiResult<Map<String, Value>> {
    if given.len() > command.options.len() {
        return Err(ApiError::bad("Este comando não aceita essas opções."));
    }
    let mut resolved = Map::new();
    for option in &command.options {
        let Some(value) = given.remove(&option.name) else {
            if option.required {
                return Err(bad_option(&option.name, "é obrigatória."));
            }
            continue;
        };
        let value = match (option.kind, value) {
            (OptionType::String, OptionValue::Text(text)) => {
                let text = text.trim().to_owned();
                let max = option.max_length.map_or(MAX_OPTION_TEXT, |n| n as usize);
                if text.is_empty()
                    || text.chars().count() > max
                    || text.chars().any(char::is_control)
                {
                    return Err(bad_option(
                        &option.name,
                        &format!("deve ter de 1 a {max} caracteres."),
                    ));
                }
                json!(text)
            }
            (OptionType::Integer, OptionValue::Int(number)) => {
                if option.min.is_some_and(|min| number < min)
                    || option.max.is_some_and(|max| number > max)
                {
                    return Err(bad_option(
                        &option.name,
                        "está fora do intervalo permitido.",
                    ));
                }
                json!(number)
            }
            (OptionType::Boolean, OptionValue::Bool(flag)) => json!(flag),
            (OptionType::User, OptionValue::Text(text)) => {
                let id = Uuid::parse_str(&text)
                    .map_err(|_| bad_option(&option.name, "deve ser uma pessoa do servidor."))?;
                require_member(&state.db, server, id)
                    .await
                    .map_err(|_| bad_option(&option.name, "deve ser uma pessoa do servidor."))?;
                let person: UserView = user::Entity::find_by_id(id)
                    .one(&state.db)
                    .await?
                    .ok_or_else(|| bad_option(&option.name, "deve ser uma pessoa do servidor."))?
                    .into();
                json!({ "id": person.id, "name": person.name, "avatar": person.avatar })
            }
            (OptionType::Channel, OptionValue::Text(text)) => {
                let id = Uuid::parse_str(&text)
                    .map_err(|_| bad_option(&option.name, "deve ser um canal do servidor."))?;
                let channel = channel::Entity::find_by_id(id)
                    .one(&state.db)
                    .await?
                    .filter(|c| c.server_id == Some(server))
                    .ok_or_else(|| bad_option(&option.name, "deve ser um canal do servidor."))?;
                // A private channel is named to nobody who doesn't see it,
                // and never to the plugin.
                if channel.private {
                    let seen = crate::privacy::can_view(&state.db, &channel, user).await?;
                    return Err(bad_option(
                        &option.name,
                        if seen {
                            "não pode ser um canal privado."
                        } else {
                            "deve ser um canal do servidor."
                        },
                    ));
                }
                json!({ "id": channel.id, "name": channel.name, "type": channel.kind })
            }
            _ => return Err(bad_option(&option.name, "tem um valor do tipo errado.")),
        };
        resolved.insert(option.name.clone(), value);
    }
    if !given.is_empty() {
        return Err(ApiError::bad("Este comando não aceita essas opções."));
    }
    Ok(resolved)
}

/// The language of an interaction: what the app sent, else the one saved in
/// the account, else Portuguese, the app's own fallback.
fn interaction_locale(sent: Option<Language>, saved: Option<&str>) -> &'static str {
    sent.or_else(|| saved.and_then(|code| serde_json::from_value(json!(code)).ok()))
        .unwrap_or(Language::PtBr)
        .code()
}

#[derive(Serialize)]
pub(crate) struct Started {
    id: Uuid,
}

/// The room, unless it is private: plugins can't enter those, nor learn who
/// is in them.
async fn public_room(state: &AppState, room: Option<Uuid>) -> ApiResult<Option<Uuid>> {
    let Some(room) = room else {
        return Ok(None);
    };
    Ok(channel::Entity::find_by_id(room)
        .one(&state.db)
        .await?
        .filter(|c| !c.private)
        .map(|c| c.id))
}

/// `POST /channels/{id}/commands`: someone uses a plugin's command here.
pub(crate) async fn run(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<RunCommand>,
) -> ApiResult<(StatusCode, Json<Started>)> {
    if input.command.len() > 32 || input.options.len() > super::manifest::MAX_OPTIONS {
        return Err(ApiError::bad("Comando inválido."));
    }
    let channel = require_channel(&state.db, id, user.id, MESSAGES).await?;
    let server = server_of(&channel)?;
    let (installation, plugin, manifest) = with_commands(&state, server)
        .await?
        .into_iter()
        .find(|(_, plugin, _)| plugin.id == input.plugin_id)
        .ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                "Este plugin não está instalado neste servidor.".into(),
            )
        })?;
    let command = manifest
        .features
        .commands
        .iter()
        .flatten()
        .find(|c| c.name == input.command)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "Comando não encontrado.".into()))?;
    let options = resolve_options(&state, server, user.id, command, input.options).await?;
    let voice_room = public_room(&state, state.realtime.user_room(user.id, server)).await?;
    let interaction = Uuid::new_v4();
    let payload = json!({
        "type": "interaction.create",
        "interaction": {
            "id": interaction, "command": command.name, "options": options,
            "serverId": server, "channelId": channel.id,
            "user": { "id": user.id, "name": user.name, "avatar": user.avatar },
            "locale": interaction_locale(input.locale, user.language.as_deref()),
            // Where the person is talking, for plugins that play in voice rooms.
            "voiceChannelId": voice_room,
        }
    });
    if !state
        .realtime
        .deliver_to_installation(installation.id, payload)
    {
        return Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            format!(
                "O plugin {} está offline agora. Tente de novo mais tarde.",
                plugin.name
            ),
        ));
    }
    state.interactions.insert(
        interaction,
        Pending {
            installation: installation.id,
            channel: channel.id,
            created: Instant::now(),
            replies: 0,
        },
    );
    Ok((StatusCode::ACCEPTED, Json(Started { id: interaction })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Reply {
    /// Chosen by the plugin; sending again with it returns the same message.
    #[serde(default)]
    client_id: Option<Uuid>,
    content: String,
}

/// `POST /plugin/v1/interactions/{id}/reply`: the plugin answers in the
/// channel where its command was used. This is the only way a plugin writes
/// in a private channel: someone who sees it called the plugin there.
pub(crate) async fn reply(
    State(state): State<AppState>,
    Extension(installation): Extension<Installation>,
    Path(id): Path<Uuid>,
    Json(input): Json<Reply>,
) -> ApiResult<Json<MessageView>> {
    installation.require(Feature::Commands)?;
    let channel = state
        .interactions
        .reply(id, installation.id)
        .ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                "Interação não encontrada ou expirada.".into(),
            )
        })?;
    let channel = channel::Entity::find_by_id(channel)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "Canal não encontrado.".into()))?;
    messages::reject_importing(&state, &channel).await?;
    let draft = Draft {
        client_id: input.client_id.unwrap_or_else(Uuid::new_v4),
        content: input.content,
        attachments: Vec::new(),
        reply_to: None,
    };
    let view = messages::post(&state, &channel, Sender::Plugin(installation.plugin), draft).await?;
    Ok(Json(view))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_are_limited_to_the_installation_and_a_few_messages() {
        let interactions = Interactions::default();
        let (id, installation, channel) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        interactions.insert(
            id,
            Pending {
                installation,
                channel,
                created: Instant::now(),
                replies: 0,
            },
        );
        assert_eq!(interactions.reply(id, Uuid::new_v4()), None);
        for _ in 0..MAX_REPLIES {
            assert_eq!(interactions.reply(id, installation), Some(channel));
        }
        assert_eq!(interactions.reply(id, installation), None);
        assert_eq!(interactions.reply(Uuid::new_v4(), installation), None);
    }

    #[test]
    fn interactions_carry_the_app_language() {
        assert_eq!(interaction_locale(Some(Language::Es), Some("en")), "es");
        assert_eq!(interaction_locale(None, Some("en")), "en");
        assert_eq!(interaction_locale(None, Some("fr")), "pt-BR");
        assert_eq!(interaction_locale(None, None), "pt-BR");
        let run: RunCommand = serde_json::from_str(
            r#"{"pluginId":"00000000-0000-0000-0000-000000000000","command":"a","locale":"en"}"#,
        )
        .unwrap();
        assert_eq!(run.locale, Some(Language::En));
        assert!(serde_json::from_str::<RunCommand>(
            r#"{"pluginId":"00000000-0000-0000-0000-000000000000","command":"a","locale":"fr"}"#,
        )
        .is_err());
    }

    #[test]
    fn option_values_keep_their_json_type() {
        let values: HashMap<String, OptionValue> =
            serde_json::from_str(r#"{"a":"x","b":3,"c":true}"#).unwrap();
        assert!(matches!(values["a"], OptionValue::Text(_)));
        assert!(matches!(values["b"], OptionValue::Int(3)));
        assert!(matches!(values["c"], OptionValue::Bool(true)));
    }
}
