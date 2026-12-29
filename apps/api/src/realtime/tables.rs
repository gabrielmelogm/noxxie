//! Table mode ("modo mesa"): the people of a room sit at tables, and each app
//! plays the other tables lower the farther they are from its own.
//!
//! Only who sits where lives here; every app draws the room and computes the
//! volumes. Table 1 always exists and the others exist while someone sits at
//! them, so there is no list of tables to keep. Whether a room is in the mode
//! is in the database (`channels.table_mode`): whoever joins brings it, and
//! turning it on or off changes the rooms with people in them.
//!
//! The mode gives no privacy: the audio still reaches everyone in the room.

use super::*;
use std::collections::BTreeSet;

/// Tables a room may have at once.
const MAX_TABLES: u8 = 6;
/// Chairs of each table. Six tables seat more people than any plan allows.
const CHAIRS: u8 = 6;
/// Seat changes an account may make in [`SEAT_WINDOW`]; the apps group theirs.
const SEAT_BUDGET: u32 = 10;
const SEAT_WINDOW: std::time::Duration = std::time::Duration::from_secs(5);

/// A chair: table from 1 to [`MAX_TABLES`], chair from 0 to [`CHAIRS`] - 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Seat {
    table: u8,
    chair: u8,
}

impl Seat {
    fn valid(self) -> bool {
        (1..=MAX_TABLES).contains(&self.table) && self.chair < CHAIRS
    }
}

/// A room in table mode.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct TableRoom {
    /// Who turned it on; null once their account is gone.
    pub by: Option<UserView>,
}

/// What someone brings when joining a room.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Arrival {
    /// The app knows the table mode. An older one gets a chair and plays
    /// everyone at the normal volume.
    pub tables: bool,
    /// The chair it had before the connection dropped.
    pub seat: Option<Seat>,
    /// The room is in table mode, as the database says.
    pub room: Option<TableRoom>,
}

fn free_chair(taken: &HashSet<Seat>, table: u8) -> Option<Seat> {
    (0..CHAIRS)
        .map(|chair| Seat { table, chair })
        .find(|seat| !taken.contains(seat))
}

/// The tables of a room: the first one and those with someone.
fn tables(taken: &HashSet<Seat>) -> BTreeSet<u8> {
    std::iter::once(1)
        .chain(taken.iter().map(|s| s.table))
        .collect()
}

/// The table a new one becomes: the lowest number not in use.
fn new_table(taken: &HashSet<Seat>) -> Option<u8> {
    let tables = tables(taken);
    (1..=MAX_TABLES).find(|table| !tables.contains(table))
}

/// Where someone who just arrived sits: the chair they had, or another at
/// that table; else the first free one, at a new table if all are full.
fn place(taken: &HashSet<Seat>, wish: Option<Seat>) -> Option<Seat> {
    wish.filter(|seat| seat.valid())
        .and_then(|seat| {
            (!taken.contains(&seat))
                .then_some(seat)
                .or_else(|| free_chair(taken, seat.table))
        })
        .or_else(|| {
            tables(taken)
                .into_iter()
                .find_map(|table| free_chair(taken, table))
        })
        .or_else(|| free_chair(taken, new_table(taken)?))
}

/// The chairs in use in a room, except by `but`.
fn taken(clients: &HashMap<Uuid, Client>, channel: Uuid, but: Option<Uuid>) -> HashSet<Seat> {
    clients
        .iter()
        .filter(|(id, _)| Some(**id) != but)
        .filter_map(|(_, c)| c.voice.as_ref().filter(|v| v.channel == channel)?.seat)
        .collect()
}

impl Hub {
    /// `table` in the events of a room: null outside the mode.
    pub(super) fn table_view(&self, channel: Uuid) -> Value {
        match self.table_rooms.lock().unwrap().get(&channel) {
            Some(room) => json!({ "by": room.by }),
            None => Value::Null,
        }
    }

    /// Forgets the mode of a room nobody is in: the next to join brings it.
    pub(super) fn prune_tables(&self, clients: &HashMap<Uuid, Client>, channel: Uuid) {
        let mut rooms = self.table_rooms.lock().unwrap();
        if rooms.contains_key(&channel)
            && !clients
                .values()
                .any(|c| c.voice.as_ref().is_some_and(|v| v.channel == channel))
        {
            rooms.remove(&channel);
        }
    }

    /// Puts a room in table mode or out of it. In the mode everyone gets a
    /// chair (`first` before the others, at `wish` if possible); out of it
    /// nobody has one.
    pub(super) fn set_tables(
        &self,
        clients: &mut HashMap<Uuid, Client>,
        channel: Uuid,
        room: Option<TableRoom>,
        first: Option<(Uuid, Option<Seat>)>,
    ) {
        let on = room.is_some();
        {
            let mut rooms = self.table_rooms.lock().unwrap();
            match room {
                Some(room) => rooms.insert(channel, room),
                None => rooms.remove(&channel),
            };
        }
        let mut people: Vec<Uuid> = clients
            .iter()
            .filter(|(_, c)| c.voice.as_ref().is_some_and(|v| v.channel == channel))
            .map(|(id, _)| *id)
            .collect();
        // The same order on every instance.
        people.sort_by_key(|id| (first.map(|f| f.0) != Some(*id), *id));
        for id in people {
            let wish = first.filter(|f| f.0 == id).and_then(|f| f.1);
            let current = clients[&id].voice.as_ref().and_then(|v| v.seat);
            let seat = match (on, current) {
                (false, _) => None,
                (true, Some(seat)) => Some(seat),
                (true, None) => place(&taken(clients, channel, Some(id)), wish),
            };
            if let Some(voice) = clients.get_mut(&id).and_then(|c| c.voice.as_mut()) {
                voice.seat = seat;
            }
        }
    }

    /// Someone turned the mode of a room on (`room`) or off, for everyone.
    pub(crate) fn table_mode(&self, channel: Uuid, room: Option<TableRoom>) {
        // Whoever is joining read the old mode: they read it again.
        self.access_changed();
        let mut clients = self.clients.lock().unwrap();
        let voice = clients
            .values()
            .find_map(|c| c.voice.as_ref().filter(|v| v.channel == channel))
            .cloned();
        // An empty room gets its mode from who joins it.
        let Some(voice) = voice else { return };
        self.set_tables(&mut clients, channel, room, None);
        self.changed(&clients, &voice);
    }

    /// Counts a seat change of an account.
    fn spend_seat(&self, user: Uuid) -> ApiResult<()> {
        let now = self.now();
        let mut seated = self.seated.lock().unwrap();
        if seated.len() > 1024 {
            seated.retain(|_, (since, _)| now.duration_since(*since) < SEAT_WINDOW);
        }
        let (since, count) = seated.entry(user).or_insert((now, 0));
        if now.duration_since(*since) >= SEAT_WINDOW {
            (*since, *count) = (now, 0);
        }
        if *count >= SEAT_BUDGET {
            return Err(ApiError(
                StatusCode::TOO_MANY_REQUESTS,
                "Você trocou de lugar muitas vezes. Aguarde alguns segundos.".into(),
            ));
        }
        *count += 1;
        Ok(())
    }

    /// Moves this connection to a chair, or (`None`) to a new table. A chair
    /// someone took first becomes the next free one of the same table.
    pub(super) fn sit(&self, id: Uuid, to: Option<Seat>) -> ApiResult<()> {
        let mut clients = self.clients.lock().unwrap();
        let client = clients.get(&id);
        let Some((user, voice)) = client.and_then(|c| Some((c.user.id, c.voice.as_ref()?))) else {
            return Err(ApiError::bad(
                "Entre numa sala de voz para escolher um lugar.",
            ));
        };
        let (channel, current) = (voice.channel, voice.seat);
        if !self.table_rooms.lock().unwrap().contains_key(&channel) {
            return Err(ApiError::bad("O modo mesa está desligado nesta sala."));
        }
        if to.is_some_and(|seat| !seat.valid()) {
            return Err(ApiError::bad("Escolha uma cadeira de uma das mesas."));
        }
        self.spend_seat(user)?;
        let others = taken(&clients, channel, Some(id));
        let seat = match to {
            Some(seat) => {
                if !tables(&others).contains(&seat.table)
                    && current.map(|c| c.table) != Some(seat.table)
                {
                    return Err(ApiError::bad("Essa mesa não existe mais."));
                }
                (!others.contains(&seat))
                    .then_some(seat)
                    .or_else(|| free_chair(&others, seat.table))
                    .ok_or_else(|| ApiError::bad("Essa mesa está cheia."))?
            }
            None => {
                let table = new_table(&others).ok_or_else(|| {
                    ApiError::bad(&format!("A sala já tem {MAX_TABLES} mesas, o limite."))
                })?;
                Seat { table, chair: 0 }
            }
        };
        if let Some(voice) = clients.get_mut(&id).and_then(|c| c.voice.as_mut()) {
            voice.seat = Some(seat);
        }
        // Also when nothing changed: the app that asked learns where it is.
        let recipients = clients
            .iter()
            .filter(|(_, c)| c.voice.as_ref().is_some_and(|v| v.channel == channel))
            .map(|(id, _)| *id)
            .collect();
        self.emit(
            recipients,
            json!({ "type": "voice.seat", "channelId": channel, "peerId": id, "seat": seat }),
            false,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: RoomLimits = RoomLimits {
        capacity: 25,
        screens: 25,
    };

    fn seat(table: u8, chair: u8) -> Seat {
        Seat { table, chair }
    }

    fn channel() -> channel::Model {
        channel::Model {
            id: Uuid::new_v4(),
            server_id: Some(Uuid::new_v4()),
            name: "voz".into(),
            kind: "voice".into(),
            created_by: None,
            created_at: Utc::now(),
            source: "local".into(),
            private: false,
            category_id: None,
            position: None,
            table_mode: false,
            table_mode_by: None,
        }
    }

    fn connect(hub: &Hub, number: u128) -> Uuid {
        let client = Client {
            user: UserView {
                id: Uuid::new_v4(),
                ..Default::default()
            },
            session: number.to_string(),
            watching: None,
            voice: None,
            typing: HashMap::new(),
            replica: Uuid::nil(),
            held: false,
        };
        let id = Uuid::from_u128(number);
        hub.clients.lock().unwrap().insert(id, client);
        id
    }

    fn enter(hub: &Hub, id: Uuid, room: &channel::Model, on: bool, wish: Option<Seat>) {
        let arrival = Arrival {
            tables: true,
            seat: wish,
            room: on.then(TableRoom::default),
        };
        hub.enter(id, room.clone(), false, false, false, ROOM, arrival)
            .unwrap();
    }

    fn seat_of(hub: &Hub, id: Uuid) -> Option<Seat> {
        hub.clients.lock().unwrap()[&id].voice.as_ref()?.seat
    }

    /// A room in table mode with this many people, numbered from 1.
    fn hall(people: u128) -> (Hub, channel::Model, Vec<Uuid>) {
        let (hub, room) = (Hub::new(), channel());
        hub.clock.store(1_000, Ordering::SeqCst);
        let ids: Vec<_> = (1..=people).map(|n| connect(&hub, n)).collect();
        for id in &ids {
            enter(&hub, *id, &room, true, None);
        }
        (hub, room, ids)
    }

    #[test]
    fn arrivals_fill_the_first_table_then_open_another() {
        let (hub, _, ids) = hall(7);
        for (i, id) in ids[..6].iter().enumerate() {
            assert_eq!(seat_of(&hub, *id), Some(seat(1, i as u8)));
        }
        assert_eq!(seat_of(&hub, ids[6]), Some(seat(2, 0)));
    }

    #[test]
    fn turning_the_mode_on_seats_everyone_the_same_way_and_off_clears_it() {
        let seats = || {
            let (hub, room) = (Hub::new(), channel());
            for n in [3, 1, 2] {
                let id = connect(&hub, n);
                enter(&hub, id, &room, false, None);
                assert_eq!(seat_of(&hub, id), None);
            }
            let epoch = hub.epoch();
            hub.table_mode(room.id, Some(TableRoom::default()));
            assert!(hub.epoch() > epoch, "whoever is joining checks again");
            let seats: Vec<_> = (1..=3)
                .map(|n| seat_of(&hub, Uuid::from_u128(n)).unwrap())
                .collect();
            hub.table_mode(room.id, None);
            assert_eq!(seat_of(&hub, Uuid::from_u128(1)), None);
            assert_eq!(hub.table_view(room.id), Value::Null);
            seats
        };
        assert_eq!(seats(), [seat(1, 0), seat(1, 1), seat(1, 2)]);
        assert_eq!(seats(), seats());
    }

    #[test]
    fn a_taken_chair_becomes_the_next_one_and_a_full_table_refuses() {
        let (hub, _, ids) = hall(7);
        hub.sit(ids[0], None).unwrap();
        // The seventh is alone at table 2; a new one is table 3.
        assert_eq!(seat_of(&hub, ids[0]), Some(seat(3, 0)));
        hub.sit(ids[1], Some(seat(3, 0))).unwrap();
        assert_eq!(seat_of(&hub, ids[1]), Some(seat(3, 1)));
        hub.sit(ids[0], Some(seat(1, 0))).unwrap();
        hub.sit(ids[1], Some(seat(1, 1))).unwrap();
        assert!(hub.sit(ids[6], Some(seat(1, 0))).is_err());
        assert_eq!(seat_of(&hub, ids[6]), Some(seat(2, 0)));
        // Table 3 went away with the last person.
        assert!(hub.sit(ids[6], Some(seat(3, 0))).is_err());
    }

    #[test]
    fn a_room_has_at_most_six_tables() {
        let (hub, _, ids) = hall(7);
        // Table 2 has the seventh; four more fill the limit.
        for id in &ids[..4] {
            hub.sit(*id, None).unwrap();
        }
        assert!(hub.sit(ids[4], None).is_err());
        // Whoever is alone at a table only swaps it for itself.
        hub.sit(ids[0], None).unwrap();
        assert_eq!(seat_of(&hub, ids[0]), Some(seat(3, 0)));
    }

    #[test]
    fn seats_are_checked_and_reach_only_the_room() {
        let (hub, room, ids) = hall(2);
        let outsider = connect(&hub, 50);
        assert!(hub.sit(outsider, Some(seat(1, 3))).is_err());
        enter(&hub, outsider, &channel(), false, None);
        assert!(hub.sit(outsider, Some(seat(1, 3))).is_err(), "mode off");
        for wrong in [seat(0, 0), seat(7, 0), seat(1, 6), seat(255, 255)] {
            assert!(hub.sit(ids[0], Some(wrong)).is_err());
        }
        let mut events = hub.events.subscribe();
        hub.sit(ids[0], Some(seat(1, 5))).unwrap();
        let event = events.try_recv().unwrap();
        let heard: HashSet<_> = event.recipients.into_iter().collect();
        assert_eq!(heard, ids.iter().copied().collect());
        assert_eq!(
            event.payload,
            json!({ "type": "voice.seat", "channelId": room.id, "peerId": ids[0],
                "seat": { "table": 1, "chair": 5 } })
        );
        assert_eq!(seat_of(&hub, ids[1]), Some(seat(1, 1)), "only one's own");
    }

    #[test]
    fn seat_changes_are_throttled_per_account() {
        let (hub, _, ids) = hall(2);
        for i in 0..SEAT_BUDGET {
            hub.sit(ids[0], Some(seat(1, 2 + (i % 2) as u8))).unwrap();
        }
        let refused = hub.sit(ids[0], Some(seat(1, 5))).unwrap_err();
        assert_eq!(refused.0, StatusCode::TOO_MANY_REQUESTS);
        hub.sit(ids[1], Some(seat(1, 5))).unwrap();
        hub.clock.fetch_add(5_000, Ordering::SeqCst);
        hub.sit(ids[0], Some(seat(1, 4))).unwrap();
    }

    #[test]
    fn who_comes_back_keeps_the_chair_even_at_an_empty_table() {
        let (hub, room) = (Hub::new(), channel());
        let (a, b, c) = (connect(&hub, 1), connect(&hub, 2), connect(&hub, 3));
        // A new process: the first one back was at table 3.
        enter(&hub, a, &room, true, Some(seat(3, 2)));
        assert_eq!(seat_of(&hub, a), Some(seat(3, 2)));
        enter(&hub, b, &room, true, Some(seat(3, 2)));
        assert_eq!(seat_of(&hub, b), Some(seat(3, 0)));
        enter(&hub, c, &room, true, Some(seat(9, 9)));
        assert_eq!(seat_of(&hub, c), Some(seat(1, 0)));
        // The room emptied: the mode is not kept from before.
        for id in [a, b, c] {
            hub.leave(id);
        }
        assert!(hub.table_rooms.lock().unwrap().is_empty());
    }

    #[test]
    fn older_apps_get_a_chair_and_say_so() {
        let (hub, room) = (Hub::new(), channel());
        let old = connect(&hub, 1);
        let arrival = Arrival {
            room: Some(TableRoom::default()),
            ..Default::default()
        };
        hub.enter(old, room.clone(), false, false, false, ROOM, arrival)
            .unwrap();
        let people = Hub::participants(&hub.clients.lock().unwrap(), room.id);
        assert_eq!(people[0]["tables"], false);
        assert_eq!(people[0]["seat"], json!({ "table": 1, "chair": 0 }));
    }

    #[test]
    fn commands_accept_only_whole_seats() {
        let parse = serde_json::from_str::<Command>;
        assert!(parse(r#"{"type":"voice.seat","table":2,"chair":0}"#).is_ok());
        assert!(parse(r#"{"type":"voice.table.new"}"#).is_ok());
        for wrong in [
            r#"{"type":"voice.seat","table":2}"#,
            r#"{"type":"voice.seat","table":-1,"chair":0}"#,
            r#"{"type":"voice.seat","table":1.5,"chair":0}"#,
            r#"{"type":"voice.seat","table":999,"chair":0}"#,
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }
}
