//! Categories: groups of a server's channels, and the order of both.
//! Whoever has Gerenciar canais creates, renames, deletes and moves them;
//! everyone else only sees them and closes the ones they want
//! (`category_collapses`, which follows the person to their other devices).
//!
//! A private category hands its access to the channels in it: the access is
//! copied to `channel_roles` and `channel_members`, and [`privacy::sees`]
//! stays the only check of who sees a channel. It is copied when a channel is
//! created in or moved into the category and when the category's access is
//! edited. A channel taken out keeps the access it has, so nothing becomes
//! public by being moved.
//!
//! Someone may see a category and not a channel in it (whose access was then
//! edited on its own), or a channel and not its category. What a person does
//! not see is never named to them (the channel shows without a category), and
//! what they do leaves it as it was: a hidden channel is not deleted with its
//! category nor given another access.
//!
//! The order is the category's `position`, then the channel's. Channels
//! without a position (new ones) come last, oldest first. Channels without a
//! category come before all categories.

use super::*;
use crate::entities::{category, category_collapse, category_member, category_role};
use axum::extract::Query;
use sea_orm::{
    sea_query::NullOrdering, ConnectionTrait, DatabaseTransaction, DbBackend, Order, Statement,
};
use std::collections::{HashMap, HashSet};

pub(crate) const MAX_CATEGORIES: usize = 50;
const MAX_NAME: usize = 40;

/// SQL condition: the user `$1` sees category `k`.
macro_rules! sees_category {
    () => {
        r#"(NOT k.private
            OR EXISTS (SELECT 1 FROM servers so WHERE so.id = k.server_id AND so.owner_id = $1)
            OR EXISTS (SELECT 1 FROM category_members cm WHERE cm.category_id = k.id AND cm.user_id = $1)
            OR EXISTS (SELECT 1 FROM category_roles cr
                       JOIN member_roles mr ON mr.role_id = cr.role_id
                        AND mr.server_id = k.server_id AND mr.user_id = $1
                       WHERE cr.category_id = k.id))"#
    };
}

/// The same answer for a category that does not exist and one the person may
/// not see.
fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "Categoria não encontrada.".into())
}

/// Someone else changed the channels meanwhile (or the place asked for is one
/// this person doesn't see, which must look the same).
fn changed_meanwhile() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "Os canais mudaram enquanto você organizava. Tente de novo.".into(),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CategoryView {
    id: Uuid,
    server_id: Uuid,
    name: String,
    /// Seen only by the owner and the roles and people chosen for it.
    private: bool,
    /// How many people see it; only on private ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    people: Option<i64>,
    /// This person keeps it closed.
    collapsed: bool,
}

/// The categories of a server this person sees.
pub(crate) async fn visible(
    db: &impl ConnectionTrait,
    server: Uuid,
    user: Uuid,
) -> ApiResult<HashSet<Uuid>> {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                "SELECT k.id FROM channel_categories k WHERE k.server_id = $2 AND ",
                sees_category!()
            ),
            [user.into(), server.into()],
        ))
        .await?;
    rows.iter()
        .map(|row| row.try_get::<Uuid>("", "id").map_err(Into::into))
        .collect()
}

/// Who sees a private category; `None` when the whole server does.
async fn audience(
    db: &impl ConnectionTrait,
    category: &category::Model,
) -> ApiResult<Option<HashSet<Uuid>>> {
    if !category.private {
        return Ok(None);
    }
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"SELECT m.user_id FROM members m
               WHERE m.server_id = $2 AND (
                   EXISTS (SELECT 1 FROM servers s WHERE s.id = $2 AND s.owner_id = m.user_id)
                   OR EXISTS (SELECT 1 FROM category_members cm
                              WHERE cm.category_id = $1 AND cm.user_id = m.user_id)
                   OR EXISTS (SELECT 1 FROM category_roles cr
                              JOIN member_roles mr ON mr.role_id = cr.role_id
                               AND mr.server_id = $2 AND mr.user_id = m.user_id
                              WHERE cr.category_id = $1))"#,
            [category.id.into(), category.server_id.into()],
        ))
        .await?;
    rows.iter()
        .map(|row| row.try_get::<Uuid>("", "user_id").map_err(Into::into))
        .collect::<ApiResult<_>>()
        .map(Some)
}

/// Whether some category of the server is not seen by everyone.
pub(crate) async fn any_private(db: &impl ConnectionTrait, server: Uuid) -> ApiResult<bool> {
    Ok(category::Entity::find()
        .filter(category::Column::ServerId.eq(server))
        .filter(category::Column::Private.eq(true))
        .one(db)
        .await?
        .is_some())
}

/// A server's categories, in order.
async fn all(db: &impl ConnectionTrait, server: Uuid) -> ApiResult<Vec<category::Model>> {
    Ok(category::Entity::find()
        .filter(category::Column::ServerId.eq(server))
        .order_by_asc(category::Column::Position)
        .order_by_asc(category::Column::Id)
        .all(db)
        .await?)
}

/// A server's channels in order, whoever may see them.
pub(crate) async fn ordered(
    db: &impl ConnectionTrait,
    server: Uuid,
) -> ApiResult<Vec<channel::Model>> {
    let places: HashMap<Uuid, usize> = all(db, server)
        .await?
        .into_iter()
        .enumerate()
        .map(|(i, c)| (c.id, i))
        .collect();
    let mut channels = channel::Entity::find()
        .filter(channel::Column::ServerId.eq(server))
        .order_by_with_nulls(channel::Column::Position, Order::Asc, NullOrdering::Last)
        .order_by_asc(channel::Column::CreatedAt)
        .order_by_asc(channel::Column::Id)
        .all(db)
        .await?;
    // `None` (no category) sorts first; the sort is stable.
    channels.sort_by_key(|c| c.category_id.and_then(|id| places.get(&id)));
    Ok(channels)
}

/// A server's channels as this person sees them, in order. A channel in a
/// category they don't see comes without one, after the ones that have none.
pub(crate) async fn channels_for(
    db: &impl ConnectionTrait,
    server: Uuid,
    user: Uuid,
) -> ApiResult<Vec<channel::Model>> {
    let hidden = privacy::hidden(db, server, user).await?;
    let visible = visible(db, server, user).await?;
    let (mut loose, mut grouped) = (Vec::new(), Vec::new());
    for mut channel in ordered(db, server).await? {
        if hidden.contains(&channel.id) {
            continue;
        }
        channel.category_id = channel.category_id.filter(|id| visible.contains(id));
        if channel.category_id.is_some() {
            grouped.push(channel);
        } else {
            loose.push(channel);
        }
    }
    loose.append(&mut grouped);
    Ok(loose)
}

/// Changes to a server's categories and order wait for each other, until the
/// transaction ends. Messages and new members don't wait.
async fn lock(tx: &DatabaseTransaction, server: Uuid) -> ApiResult<()> {
    tx.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT 1 FROM servers WHERE id = $1 FOR NO KEY UPDATE",
        [server.into()],
    ))
    .await?;
    Ok(())
}

/// Numbers these channels, all of the same group, in this order. Returns
/// whether any changed place.
async fn number_channels(db: &impl ConnectionTrait, ids: &[Uuid]) -> ApiResult<bool> {
    Ok(db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"UPDATE channels c SET position = o.position
               FROM unnest($1::uuid[]) WITH ORDINALITY AS o(id, position)
               WHERE c.id = o.id AND c.position IS DISTINCT FROM o.position"#,
            [ids.to_vec().into()],
        ))
        .await?
        .rows_affected()
        > 0)
}

async fn number_categories(db: &impl ConnectionTrait, ids: &[Uuid]) -> ApiResult<bool> {
    Ok(db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"UPDATE channel_categories k SET position = o.position
               FROM unnest($1::uuid[]) WITH ORDINALITY AS o(id, position)
               WHERE k.id = o.id AND k.position <> o.position"#,
            [ids.to_vec().into()],
        ))
        .await?
        .rows_affected()
        > 0)
}

/// Tells whoever has the server open to load its categories and channels
/// again. It says nothing about them, as each person sees their own.
fn publish_changed(state: &AppState, server: Uuid, only: Option<&HashSet<Uuid>>) {
    state.realtime.publish_server_to(
        server,
        only,
        serde_json::json!({ "type": "categories.changed", "serverId": server }),
    );
}

/// A category this member sees.
async fn seen(state: &AppState, id: Uuid, user: Uuid) -> ApiResult<category::Model> {
    let category = category::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(not_found)?;
    require_member(&state.db, category.server_id, user).await?;
    if !visible(&state.db, category.server_id, user)
        .await?
        .contains(&id)
    {
        return Err(not_found());
    }
    Ok(category)
}

/// A category this person sees and may change.
async fn managed(state: &AppState, id: Uuid, user: Uuid) -> ApiResult<category::Model> {
    let category = seen(state, id, user).await?;
    roles::require(
        &state.db,
        category.server_id,
        user,
        roles::Permission::ManageChannels,
    )
    .await?;
    Ok(category)
}

/// The category again, now that no one else can change it.
async fn reload(tx: &DatabaseTransaction, id: Uuid) -> ApiResult<category::Model> {
    category::Entity::find_by_id(id)
        .one(tx)
        .await?
        .ok_or_else(not_found)
}

async fn access_of(
    db: &impl ConnectionTrait,
    category: &category::Model,
) -> ApiResult<privacy::Access> {
    let mut roles: Vec<Uuid> = category_role::Entity::find()
        .filter(category_role::Column::CategoryId.eq(category.id))
        .all(db)
        .await?
        .into_iter()
        .map(|r| r.role_id)
        .collect();
    roles.sort();
    let mut members: Vec<Uuid> = category_member::Entity::find()
        .filter(category_member::Column::CategoryId.eq(category.id))
        .all(db)
        .await?
        .into_iter()
        .map(|m| m.user_id)
        .collect();
    members.sort();
    Ok(privacy::Access {
        private: category.private,
        roles,
        members,
    })
}

async fn store_access(
    db: &impl ConnectionTrait,
    category: &category::Model,
    access: &privacy::Access,
) -> ApiResult<()> {
    category_role::Entity::delete_many()
        .filter(category_role::Column::CategoryId.eq(category.id))
        .exec(db)
        .await?;
    category_member::Entity::delete_many()
        .filter(category_member::Column::CategoryId.eq(category.id))
        .exec(db)
        .await?;
    category::Entity::update_many()
        .col_expr(category::Column::Private, access.private.into())
        .filter(category::Column::Id.eq(category.id))
        .exec(db)
        .await?;
    if !access.roles.is_empty() {
        category_role::Entity::insert_many(access.roles.iter().map(|role| {
            category_role::ActiveModel {
                category_id: Set(category.id),
                role_id: Set(*role),
            }
        }))
        .exec_without_returning(db)
        .await?;
    }
    if !access.members.is_empty() {
        category_member::Entity::insert_many(access.members.iter().map(|user| {
            category_member::ActiveModel {
                category_id: Set(category.id),
                server_id: Set(category.server_id),
                user_id: Set(*user),
            }
        }))
        .exec_without_returning(db)
        .await?;
    }
    Ok(())
}

/// The category a channel is being created in, and the access it hands over
/// when private. Waits for changes to the category under way.
pub(crate) async fn for_new_channel(
    tx: &DatabaseTransaction,
    server: Uuid,
    category: Uuid,
    user: Uuid,
) -> ApiResult<Option<privacy::Access>> {
    lock(tx, server).await?;
    if !visible(tx, server, user).await?.contains(&category) {
        return Err(not_found());
    }
    let category = reload(tx, category).await?;
    Ok(if category.private {
        Some(access_of(tx, &category).await?)
    } else {
        None
    })
}

fn category_name(name: &str) -> ApiResult<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(ApiError::bad(
            "O nome da categoria deve ter entre 1 e 40 caracteres.",
        ));
    }
    content_filter::check(&name)?;
    Ok(name)
}

async fn view(
    db: &impl ConnectionTrait,
    category: category::Model,
    collapsed: bool,
) -> ApiResult<CategoryView> {
    let people = audience(db, &category).await?.map(|a| a.len() as i64);
    Ok(CategoryView {
        id: category.id,
        server_id: category.server_id,
        name: category.name,
        private: category.private,
        people,
        collapsed,
    })
}

async fn is_collapsed(db: &impl ConnectionTrait, category: Uuid, user: Uuid) -> ApiResult<bool> {
    Ok(category_collapse::Entity::find_by_id((user, category))
        .one(db)
        .await?
        .is_some())
}

/// The categories this member sees, in order.
pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<CategoryView>>> {
    require_member(&state.db, id, user.id).await?;
    let visible = visible(&state.db, id, user.id).await?;
    let collapsed: HashSet<Uuid> = category_collapse::Entity::find()
        .filter(category_collapse::Column::UserId.eq(user.id))
        .filter(category_collapse::Column::CategoryId.is_in(visible.iter().copied()))
        .all(&state.db)
        .await?
        .into_iter()
        .map(|c| c.category_id)
        .collect();
    let mut views = Vec::new();
    for category in all(&state.db, id).await? {
        if visible.contains(&category.id) {
            let closed = collapsed.contains(&category.id);
            views.push(view(&state.db, category, closed).await?);
        }
    }
    Ok(Json(views))
}

#[derive(Deserialize)]
pub(crate) struct CategoryInput {
    name: String,
    /// Seen only by the owner, `roles` and `members` (and its creator).
    #[serde(default)]
    private: bool,
    #[serde(default)]
    roles: Vec<Uuid>,
    #[serde(default)]
    members: Vec<Uuid>,
}

/// Creates a category, after the others.
pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<CategoryInput>,
) -> ApiResult<(StatusCode, Json<CategoryView>)> {
    let (server, _) =
        roles::require(&state.db, id, user.id, roles::Permission::ManageChannels).await?;
    let name = category_name(&input.name)?;
    let mut access = privacy::AccessInput {
        private: input.private,
        roles: input.roles,
        members: input.members,
    };
    // Whoever creates a private category keeps seeing it.
    if access.private && server.owner_id != user.id && !access.members.contains(&user.id) {
        access.members.push(user.id);
    }
    let tx = state.db.begin().await?;
    lock(&tx, id).await?;
    let access = privacy::validate(&tx, id, access).await?;
    let existing = all(&tx, id).await?;
    if existing.len() >= MAX_CATEGORIES {
        return Err(ApiError::bad(
            "Este servidor já tem o máximo de 50 categorias.",
        ));
    }
    if existing.is_empty() {
        // Without categories the apps show text channels first and then the
        // voice rooms; with them, one list. It starts as it looked.
        let mut channels = ordered(&tx, id).await?;
        channels.sort_by_key(|c| c.kind != "text");
        let ids: Vec<Uuid> = channels.iter().map(|c| c.id).collect();
        number_channels(&tx, &ids).await?;
    }
    let category = category::ActiveModel {
        id: Set(Uuid::new_v4()),
        server_id: Set(id),
        name: Set(name),
        position: Set(existing.last().map_or(1, |last| last.position + 1)),
        private: Set(access.private),
        created_at: Set(Utc::now()),
    }
    .insert(&tx)
    .await?;
    if access.private {
        store_access(&tx, &category, &access).await?;
    }
    tx.commit().await?;
    let seen_by = audience(&state.db, &category).await?;
    publish_changed(&state, id, seen_by.as_ref());
    Ok((
        StatusCode::CREATED,
        Json(view(&state.db, category, false).await?),
    ))
}

/// Only what is sent changes.
#[derive(Deserialize)]
pub(crate) struct CategoryUpdate {
    name: Option<String>,
    /// Who sees it, which its channels then follow.
    access: Option<privacy::AccessInput>,
}

/// Renames a category or changes who sees it and its channels.
pub(crate) async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<CategoryUpdate>,
) -> ApiResult<Json<CategoryView>> {
    let name = input.name.as_deref().map(category_name).transpose()?;
    let access_guard = match input.access {
        Some(_) => Some(state.realtime.access.write().await),
        None => None,
    };
    let server = managed(&state, id, user.id).await?.server_id;
    let tx = state.db.begin().await?;
    lock(&tx, server).await?;
    let mut category = reload(&tx, id).await?;
    if let Some(name) = name {
        let mut active: category::ActiveModel = category.into();
        active.name = Set(name);
        category = active.update(&tx).await?;
    }
    if let Some(access) = input.access {
        let access = privacy::validate(&tx, server, access).await?;
        store_access(&tx, &category, &access).await?;
        category.private = access.private;
        // A channel whose access was closed to this person stays closed: they
        // can't open it to themselves through the category.
        let hidden = privacy::hidden(&tx, server, user.id).await?;
        for channel in ordered(&tx, server).await? {
            if channel.category_id == Some(id) && !hidden.contains(&channel.id) {
                privacy::store(&tx, server, channel.id, &access).await?;
            }
        }
        privacy::commit_access(&state, tx, server).await?;
        drop(access_guard);
        privacy::publish_changed(&state, server).await?;
    } else {
        tx.commit().await?;
        let seen_by = audience(&state.db, &category).await?;
        publish_changed(&state, server, seen_by.as_ref());
    }
    let collapsed = is_collapsed(&state.db, id, user.id).await?;
    Ok(Json(view(&state.db, category, collapsed).await?))
}

/// Who has access to a category; anyone who sees it may ask.
pub(crate) async fn access(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<privacy::AccessView>> {
    let category = seen(&state, id, user.id).await?;
    Ok(Json(access_of(&state.db, &category).await?.into()))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Channels {
    /// They stay, without a category.
    #[default]
    Keep,
    Delete,
}

#[derive(Deserialize)]
pub(crate) struct RemoveQuery {
    /// What happens to the channels in it.
    #[serde(default)]
    channels: Channels,
}

/// Deletes a category, with its channels (and their messages) or moving them
/// up, in the same order, after the channels without a category. A channel
/// the person doesn't see is always kept.
pub(crate) async fn remove(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Query(query): Query<RemoveQuery>,
) -> ApiResult<StatusCode> {
    let _access = state.realtime.access.write().await;
    let server = managed(&state, id, user.id).await?.server_id;
    let tx = state.db.begin().await?;
    lock(&tx, server).await?;
    reload(&tx, id).await?;
    let hidden = privacy::hidden(&tx, server, user.id).await?;
    let mut deleted = Vec::new();
    let mut loose = Vec::new();
    for channel in ordered(&tx, server).await? {
        if channel.category_id.is_none() {
            loose.push(channel.id);
        } else if channel.category_id == Some(id) {
            if matches!(query.channels, Channels::Delete) && !hidden.contains(&channel.id) {
                // Only who saw a private channel hears it is gone.
                let audience = privacy::audience(&tx, &channel).await?;
                deleted.push((channel.id, audience));
            } else {
                loose.push(channel.id);
            }
        }
    }
    // Messages, read marks, access lists, silences and Discord imports go
    // with the channels (ON DELETE CASCADE).
    channel::Entity::delete_many()
        .filter(channel::Column::Id.is_in(deleted.iter().map(|(id, _)| *id)))
        .exec(&tx)
        .await?;
    // The channels left lose the category here (ON DELETE SET NULL).
    category::Entity::delete_by_id(id).exec(&tx).await?;
    number_channels(&tx, &loose).await?;
    tx.commit().await?;
    if !deleted.is_empty() {
        let everyone = servers::member_ids(&state.db, server).await?;
        for (channel, audience) in deleted {
            state.realtime.publish_users(
                audience.as_ref().unwrap_or(&everyone),
                serde_json::json!({ "type": "channel.deleted", "serverId": server, "channelId": channel }),
            );
            state.realtime.remove_channel(channel);
        }
    }
    publish_changed(&state, server, None);
    Ok(StatusCode::NO_CONTENT)
}

/// Closes (`PUT`) or opens (`DELETE`) a category for this person only, on all
/// their devices.
pub(crate) async fn collapse(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    method: Method,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let category = seen(&state, id, user.id).await?;
    let collapsed = method == Method::PUT;
    if collapsed {
        category_collapse::Entity::insert(category_collapse::ActiveModel {
            user_id: Set(user.id),
            category_id: Set(id),
        })
        .on_conflict(
            OnConflict::columns([
                category_collapse::Column::UserId,
                category_collapse::Column::CategoryId,
            ])
            .do_nothing()
            .to_owned(),
        )
        .exec_without_returning(&state.db)
        .await?;
    } else {
        category_collapse::Entity::delete_by_id((user.id, id))
            .exec(&state.db)
            .await?;
    }
    state.realtime.publish_users(
        &HashSet::from([user.id]),
        serde_json::json!({
            "type": "category.collapsed", "serverId": category.server_id,
            "categoryId": id, "collapsed": collapsed
        }),
    );
    Ok(StatusCode::NO_CONTENT)
}

/// One change of place: two people moving things at the same time each keep
/// what they did.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum MoveInput {
    Channel {
        id: Uuid,
        /// Where it goes; null takes it out of the categories.
        #[serde(default)]
        category_id: Option<Uuid>,
        /// The channel it goes before; null puts it last.
        #[serde(default)]
        before_id: Option<Uuid>,
    },
    /// Its channels go along.
    Category {
        id: Uuid,
        #[serde(default)]
        before_id: Option<Uuid>,
    },
}

/// Moves a channel or a category to another place in the server's list.
pub(crate) async fn reorder(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<MoveInput>,
) -> ApiResult<StatusCode> {
    let access_guard = state.realtime.access.write().await;
    roles::require(&state.db, id, user.id, roles::Permission::ManageChannels).await?;
    let tx = state.db.begin().await?;
    lock(&tx, id).await?;
    let visible = visible(&tx, id, user.id).await?;
    match input {
        MoveInput::Category {
            id: moved,
            before_id,
        } => {
            if !visible.contains(&moved) {
                return Err(not_found());
            }
            let mut ids: Vec<Uuid> = all(&tx, id).await?.into_iter().map(|c| c.id).collect();
            ids.retain(|c| *c != moved);
            let place = match before_id {
                Some(before) => ids
                    .iter()
                    .position(|c| *c == before && visible.contains(c))
                    .ok_or_else(changed_meanwhile)?,
                None => ids.len(),
            };
            ids.insert(place, moved);
            let changed = number_categories(&tx, &ids).await?;
            tx.commit().await?;
            if changed {
                publish_changed(&state, id, None);
            }
        }
        MoveInput::Channel {
            id: moved,
            category_id: target,
            before_id,
        } => {
            let channels = ordered(&tx, id).await?;
            let hidden = privacy::hidden(&tx, id, user.id).await?;
            let find = |wanted: Uuid| {
                channels
                    .iter()
                    .find(|c| c.id == wanted && !hidden.contains(&c.id))
            };
            let channel = find(moved).ok_or_else(privacy::not_found)?;
            if target.is_some_and(|c| !visible.contains(&c)) {
                return Err(not_found());
            }
            let unseen =
                |c: &channel::Model| c.category_id.is_some_and(|id| !visible.contains(&id));
            // Its category isn't theirs to see, so neither is taking it out.
            if target.is_none() && unseen(channel) {
                return Ok(StatusCode::NO_CONTENT);
            }
            let mut ids: Vec<Uuid> = channels
                .iter()
                .filter(|c| c.category_id == target && c.id != moved)
                .map(|c| c.id)
                .collect();
            let place = match before_id {
                Some(before) => match find(before).ok_or_else(changed_meanwhile)? {
                    // It shows after the channels without a category.
                    before if target.is_none() && unseen(before) => ids.len(),
                    before => ids
                        .iter()
                        .position(|c| *c == before.id)
                        .ok_or_else(changed_meanwhile)?,
                },
                None => ids.len(),
            };
            ids.insert(place, moved);
            let entered = channel.category_id != target;
            if entered {
                channel::Entity::update_many()
                    .col_expr(channel::Column::CategoryId, target.into())
                    .filter(channel::Column::Id.eq(moved))
                    .exec(&tx)
                    .await?;
            }
            let changed = number_channels(&tx, &ids).await? || entered;
            let category = match target.filter(|_| entered) {
                Some(target) => Some(reload(&tx, target).await?),
                None => None,
            };
            if let Some(category) = category.filter(|c| c.private) {
                let access = access_of(&tx, &category).await?;
                privacy::store(&tx, id, moved, &access).await?;
                privacy::commit_access(&state, tx, id).await?;
                drop(access_guard);
                privacy::publish_changed(&state, id).await?;
            } else {
                tx.commit().await?;
                if changed {
                    publish_changed(&state, id, None);
                }
            }
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_names() {
        assert_eq!(
            category_name("  Meus   projetos ").unwrap(),
            "Meus projetos"
        );
        assert!(category_name(&"á".repeat(40)).is_ok());
        assert!(category_name(&"á".repeat(41)).is_err());
        assert!(category_name(" \n ").is_err());
        assert!(category_name("a\u{0}b").is_err());
    }
}
