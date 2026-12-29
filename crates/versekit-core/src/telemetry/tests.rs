// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 Xharig
//
// SPDX-License-Identifier: GPL-3.0-only
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, version 3.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

use super::board::{Board, Kind, MOST, Preset, SIZES};
use super::catalog::{CATALOG, Group, Reading, shown_in};
use super::http2::{self, End};
use super::passphrase::{Offer, Passphrase};
use super::wire::{self, Raw, Writer};
use super::*;
use crate::jsonio::Value;
use crate::language::Lang;
use std::io::{self, Read, Write};

fn state_of(messages: &[Vec<u8>], now: Instant) -> State {
    let mut state = State::default();
    for message in messages {
        assert!(state.take(message, now));
    }
    state
}

#[test]
fn weapon_mounts_keep_order_and_expire_with_the_group() {
    let now = Instant::now();
    let guns = Writer::new()
        .message(4, Writer::new().text(1, "A").flag(2, true).flag(4, true))
        .message(4, Writer::new().text(1, "A").flag(2, true).flag(3, true))
        .message(4, Writer::new());
    let mut state = state_of(&[Writer::new().message(4, guns).finish()], now);
    assert_eq!(
        state.weapons(now).unwrap(),
        [
            Weapon { name: "A".into(), powered: true, ready: false, in_preset: true },
            Weapon { name: "A".into(), powered: true, ready: true, in_preset: false },
            Weapon { name: String::new(), powered: false, ready: false, in_preset: false },
        ]
    );
    assert_eq!(state.weapons(now + FRESH + Duration::from_secs(1)), None);
    assert!(state.take(&Writer::new().message(4, Writer::new()).finish(), now));
    assert_eq!(state.weapons(now), Some(vec![]));
}

fn number(state: &State, key: &str, now: Instant) -> f64 {
    state.read_key(key, now).and_then(|r| r.number()).unwrap_or_else(|| panic!("{key} has no number"))
}

#[test]
fn the_values_of_a_flight_come_out_of_the_message_with_their_meaning() {
    let now = Instant::now();
    let state = state_of(&sample::flying(), now);
    assert_eq!(state.read_key("konto", now), Some(Reading::Whole(sample::BALANCE)));
    assert!((number(&state, "tempo", now) - 122.6).abs() < 0.01);
    assert!((number(&state, "kurs", now) - 332.1).abs() < 0.01);
    assert!((number(&state, "zustand", now) - 0.98).abs() < 0.001);
    assert!((number(&state, "schilde", now) - 1.0).abs() < 0.001);
    assert!((number(&state, "g_kraft", now) - 6.37).abs() < 0.001);
    assert!((number(&state, "g_hoechst", now) - 7.13).abs() < 0.001);
    assert_eq!(state.read_key("waffen", now), Some(Reading::Whole(4)));
    assert_eq!(state.read_key("taeuschkoerper", now), Some(Reading::Whole(48)));
    assert_eq!(state.read_key("stoerer", now), Some(Reading::Whole(5)));
    assert_eq!(state.read_key("modus", now), Some(Reading::Choice("tm_c_scm")));
    assert_eq!(state.read_key("fahrwerk", now), Some(Reading::Choice("tm_c_ausgefahren")));
    assert_eq!(state.read_key("fortbewegung", now), Some(Reading::Choice("tm_c_sitzend")));
    assert_eq!(state.read_key("ifcs_naehe", now), Some(Reading::Choice("tm_c_aus")));
    assert_eq!(state.read_key("ifcs_esp", now), Some(Reading::Choice("tm_c_an")));
    assert_eq!(state.read_key("strom_gravitation", now), Some(Reading::Flag(false)));
    assert_eq!(state.read_key("strom_kraftwerke", now), Some(Reading::Flag(true)));
    assert_eq!(state.read_key("schiff_klasse", now), Some(Reading::Text("ANVL_Lightning_F8C".into())));
    assert!((number(&state, "hunger", now) - 0.82).abs() < 0.001);
    assert!((number(&state, "koerpertemperatur", now) - 36.5).abs() < 0.001);
}

/// LIVE 4.10.3 sends no shields, health and master mode of the ship: they are not there, and the health is no 0 %.
/// The PTU of 5.0 sends them, also a health of 0 beside its shields.
#[test]
fn the_health_shields_and_mode_of_live_are_not_there_and_the_health_is_no_zero() {
    let now = Instant::now();
    let live = state_of(&sample::flying_live(), now);
    for key in ["zustand", "quantum", "schilde", "schild_schwaechste", "schild_seiten", "modus", "modus_bereit"] {
        assert_eq!(live.read_key(key, now), None, "{key} in LIVE");
    }
    assert!((number(&live, "tempo", now) - 122.6).abs() < 0.01, "the rest of the ship is there");
    assert!((number(&live, "wasserstoff", now) - 0.9992).abs() < 0.001, "the hydrogen comes right in LIVE");
    assert_eq!(live.read_key("schiff_klasse", now), Some(Reading::Text("ANVL_Lightning_F8C".into())));
    let ptu = state_of(&sample::flying(), now);
    assert!((number(&ptu, "zustand", now) - 0.98).abs() < 0.001);
    assert!((number(&ptu, "quantum", now) - 0.85).abs() < 0.001);
    // An empty quantum tank of 5.0 beside its shields is 0 %, not missing.
    let ship = Writer::new().text(2, "SHIP").message(10, Writer::new().float(1, 1.0));
    let ship = ship.message(8, Writer::new().message(3, Writer::new().float(3, 0.0)));
    let empty = Writer::new().message(3, Writer::new().message(2, ship)).finish();
    assert_eq!(state_of(&[empty], now).read_key("quantum", now), Some(Reading::Number(0.0)));
    // A wreck of 5.0: its health of 0 is not sent, but its shields are.
    let wreck = Writer::new()
        .message(3, Writer::new().message(2, Writer::new().text(2, "SHIP").message(10, Writer::new().float(1, 0.0))))
        .finish();
    assert_eq!(state_of(&[wreck], now).read_key("zustand", now), Some(Reading::Number(0.0)));
    // A value above 0 counts also without them.
    let whole =
        Writer::new().message(3, Writer::new().message(2, Writer::new().text(2, "SHIP").float(11, 0.5))).finish();
    assert_eq!(state_of(&[whole], now).read_key("zustand", now), Some(Reading::Number(0.5)));
}

/// The game sends the setting of the pilot in `enabled`: G-Safe switched off, a speed limiter not set and the
/// decoupled flight are "off", not "not fitted". `active` says whether it takes effect right now.
#[test]
fn a_setting_the_pilot_switched_off_is_off_and_not_missing() {
    let now = Instant::now();
    for (enabled, active, word) in
        [(false, false, "tm_c_aus"), (false, true, "tm_c_aus"), (true, false, "tm_c_an"), (true, true, "tm_c_an")]
    {
        let availability = Writer::new().flag(1, enabled).flag(2, active);
        let settings = Writer::new().message(1, availability);
        let settings = Writer::new().message(2, Writer::new().message(8, Writer::new().message(2, settings)));
        let message = Writer::new().message(3, settings).finish();
        let state = state_of(&[message], now);
        assert_eq!(state.read_key("ifcs_gekoppelt", now), Some(Reading::Choice(word)), "{enabled} {active}");
    }
}

#[test]
fn all_systems_are_on_without_the_gravity_generators_and_off_with_any_other_part_off() {
    let now = Instant::now();
    let read = |off: u32| {
        let power = (1..=9).fold(Writer::new(), |w, n| w.flag(n, n != off));
        let vehicle = Writer::new().message(2, Writer::new().message(9, power));
        let state = state_of(&[Writer::new().message(3, vehicle).finish()], now);
        state.read_key("strom_alle", now)
    };
    assert_eq!(read(0), Some(Reading::Flag(true)));
    assert_eq!(read(6), Some(Reading::Flag(true)), "gravity generators");
    for off in [1, 2, 3, 4, 5, 7, 8, 9] {
        assert_eq!(read(off), Some(Reading::Flag(false)), "{off}");
    }
}

/// The light amplification is the turret's while the frame of a turret comes, otherwise the ship's.
#[test]
fn the_light_amplification_is_read_from_the_turret_first_and_from_the_ship_otherwise() {
    let now = Instant::now();
    let ship = || {
        let settings = Writer::new().flag(19, true);
        let flight = Writer::new().message(2, Writer::new().message(8, Writer::new().message(2, settings)));
        Writer::new().message(3, flight)
    };
    let state = state_of(&[ship().finish()], now);
    assert_eq!(state.read_key("lichtverstaerkung", now), Some(Reading::Flag(true)));
    let turret = ship().message(8, Writer::new().flag(1, false)).finish();
    let state = state_of(&[turret], now);
    assert_eq!(state.read_key("lichtverstaerkung", now), Some(Reading::Flag(false)));
}

#[test]
fn what_the_game_does_not_send_is_none_and_not_zero() {
    let now = Instant::now();
    let state = state_of(&sample::flying(), now);
    // The largest float means: no ground below, no height.
    assert_eq!(state.read_key("hoehe", now), None);
    assert_eq!(state.read_key("radarhoehe", now), None);
    // A message missing on the way: G-Safe is not on this ship's list.
    assert_eq!(state.read_key("ifcs_gsafe", now), None);
    // An empty text is no text.
    assert_eq!(state.read_key("hersteller", now), None);
    // No event came yet: no last event, but counts of zero.
    assert_eq!(state.read_key("ereignis_letztes", now), None);
    assert_eq!(state.read_key("ereignis_tode", now), Some(Reading::Whole(0)));
    // Nothing came at all: nothing, not even a zero count.
    let empty = State::default();
    for entry in CATALOG {
        assert_eq!(empty.read(entry, now), None, "{} without any message", entry.key);
    }
}

#[test]
fn star_chart_location_requires_fresh_leaf_and_no_quantum_travel() {
    let reader = Reader::sample();
    assert!(reader.chart_location().travelling);
    assert!(reader.chart_location().site.is_none());
    let place = |id: &str| {
        let path = Writer::new()
            .message(1, Writer::new().text(1, "Stanton"))
            .message(1, Writer::new().text(1, id).text(2, "Lorville"));
        Writer::new().message(6, Writer::new().message(2, Writer::new().int(1, 1).message(6, path))).finish()
    };
    let set = |id, time| reader.shared.lock().unwrap().state = state_of(&[place(id)], time);
    set("Stanton1_Lorville", Instant::now());
    assert_eq!(reader.chart_location().site.as_deref(), Some("Stanton1_Lorville"));
    set("", Instant::now());
    assert_eq!(reader.chart_location().root.as_deref(), Some("Stanton"));
    assert!(reader.chart_location().site.is_none());
    set("Stanton1_Lorville", Instant::now() - FRESH - Duration::from_secs(1));
    assert!(reader.chart_location().site.is_none());
    set("Stanton1_Lorville", Instant::now());
    reader.shared.lock().unwrap().link = Link::Waiting;
    assert!(reader.chart_location().site.is_none());
}

#[test]
fn star_chart_forgets_ship_immediately_on_foot() {
    let reader = Reader::sample();
    assert_eq!(reader.chart_ship().as_deref(), Some("anvl_lightning_f8c"));
    let now = Instant::now();
    for message in sample::on_foot() {
        reader.shared.lock().unwrap().state.take(&message, now);
    }
    assert!(reader.chart_ship().is_none());
}

#[test]
fn the_ship_values_go_when_the_ship_group_stops_coming() {
    let start = Instant::now();
    let mut state = state_of(&sample::flying(), start);
    assert!(state.has_group(3, start));
    let later = start + FRESH + Duration::from_millis(100);
    for message in sample::on_foot() {
        state.take(&message, later);
    }
    assert!(!state.has_group(3, later));
    assert!(state.received_number("tempo", start).is_some());
    assert_eq!(state.received_number("tempo", later), None);
    assert_eq!(state.read_key("tempo", later), None);
    assert_eq!(state.read_key("waffen", later), None);
    assert_eq!(state.read_key("fortbewegung", later), Some(Reading::Choice("tm_c_zu_fuss")));
    assert_eq!(state.read_key("konto", later), Some(Reading::Whole(sample::BALANCE)));
}

#[test]
fn events_are_counted_in_their_order_and_a_dead_player_has_no_health() {
    let now = Instant::now();
    let state = state_of(&sample::crash(), now);
    assert_eq!(state.read_key("ereignis_tode", now), Some(Reading::Whole(1)));
    assert_eq!(state.read_key("ereignis_niedergestreckt", now), Some(Reading::Whole(1)));
    assert_eq!(state.read_key("ereignis_sitz_raus", now), Some(Reading::Whole(1)));
    assert_eq!(state.read_key("ereignis_letztes", now), Some(Reading::Choice("tm_c_ereignis_niedergestreckt")));
    assert_eq!(state.read_key("gesundheit", now), Some(Reading::Number(0.0)));
}

#[test]
fn an_injured_player_has_the_health_the_game_shows_and_keeps_the_injury() {
    // As the game sent it for an injured player whose HUD showed 95 %: current and max of the health both 95.16.
    let gauge = |current: f32, most: f32| super::wire::Writer::new().float(1, current).float(2, most);
    let vitals = super::wire::Writer::new().message(1, gauge(95.161_285, 95.161_285)).message(2, gauge(1.0, 1.0));
    let message = super::wire::Writer::new().message(6, super::wire::Writer::new().message(1, vitals)).finish();
    let now = Instant::now();
    let state = state_of(&[message], now);
    let Some(Reading::Number(health)) = state.read_key("gesundheit", now) else { panic!("no health") };
    assert_eq!(state.received_number("gesundheit", now), Some(health));
    assert!((health - 0.951_612_85).abs() < 1e-6, "the share of 100, not of the sunken max: {health}");
    assert_eq!(state.read_key("sauerstoff", now), Some(Reading::Number(1.0)), "oxygen keeps its own max of 1");
    // The injury of the log stays while the health stands at 95 %.
    let mut body = super::biometrics::Body::default();
    body.step(Some(1.0), Some(0), Some(0));
    body.hurt(super::biometrics::Part::ALL[0], 3, Some(health));
    for _ in 0..3 {
        body.step(Some(health), Some(0), Some(0));
    }
    assert!(body.any(), "the injury stands while the health is not full");
}

/// The intoxication the game leaves out (as it did at 27 % drugs in the blood) is no value, not a level of 0: its
/// tile goes with the empty ones; a level the game sends above 0 is read.
#[test]
fn a_missing_intoxication_is_no_value_and_a_sent_level_is_read() {
    let gauge = |current: f32| Writer::new().float(1, current).float(2, 100.0);
    let vitals = |level: Option<i64>| {
        let base = Writer::new().message(1, gauge(100.0)).float(7, 60.0);
        match level {
            Some(l) => base.int(10, l),
            None => base,
        }
    };
    let now = Instant::now();
    let message = |level| Writer::new().message(6, Writer::new().message(1, vitals(level))).finish();
    assert_eq!(state_of(&[message(None)], now).read_key("rausch", now), None, "left out: no value");
    assert_eq!(state_of(&[message(Some(0))], now).read_key("rausch", now), None, "0: no value");
    assert_eq!(state_of(&[message(Some(2))], now).read_key("rausch", now), Some(Reading::Whole(2)), "a level is read");
    // Counter check: the pulse of the same message stands.
    assert!(state_of(&[message(None)], now).read_key("puls", now).is_some());
}

#[test]
fn a_negative_balance_and_broken_bytes_are_read_as_they_are() {
    let message = Writer::new().message(6, Writer::new().message(2, Writer::new().int(4, -1234))).finish();
    let now = Instant::now();
    let state = state_of(&[message], now);
    assert_eq!(state.read_key("konto", now), Some(Reading::Whole(-1234)));
    let mut broken = State::default();
    assert!(!broken.take(&[0x0A, 0x05, 0x01], now), "a length past the end is no message");
    assert!(!broken.take(&[0x07], now), "wire type 7 does not exist");
    assert_eq!(wire::varint(&[0xFF; 11], 0), None);
}

#[test]
fn packed_and_single_floats_are_both_read() {
    let packed = Writer::new().packed_floats(2, &[0.5, 0.25]).finish();
    let single = Writer::new().float(2, 0.5).float(2, 0.25).finish();
    for bytes in [packed, single] {
        let fields = wire::fields(&bytes).unwrap();
        assert_eq!(wire::floats(&fields, 2), vec![0.5, 0.25]);
    }
    let text = Writer::new().text(1, "a").finish();
    let fields = wire::fields(&text).unwrap();
    assert_eq!(wire::last(&fields, 1), Some(Raw::Bytes(b"a")));
}

#[test]
fn every_value_has_its_own_key_and_a_name_in_both_languages() {
    let mut keys = std::collections::HashSet::new();
    for entry in CATALOG {
        assert!(keys.insert(entry.key), "{} twice", entry.key);
        assert!(entry.key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'), "{}", entry.key);
        for lang in [Lang::De, Lang::En] {
            let name = crate::language::text_in(lang, &entry.text_key());
            assert!(name.is_some_and(|n| !n.trim().is_empty()), "{} has no name in {lang:?}", entry.key);
        }
    }
    for group in Group::ALL {
        assert!(catalog::of_group(group).next().is_some(), "{group:?} is empty");
        for lang in [Lang::De, Lang::En] {
            assert!(crate::language::text_in(lang, group.text_key()).is_some(), "{group:?}");
        }
    }
}

#[test]
fn every_named_state_and_word_has_a_text_in_both_languages() {
    let mut keys: Vec<&str> = vec!["tm_c_an", "tm_c_aus", "tm_c_ja", "tm_c_nein", "tm_c_nicht_da"];
    keys.extend(catalog::EVENT_NAMES.iter().filter(|k| !k.is_empty()));
    for entry in CATALOG {
        if let catalog::Source::Choice(_, names) = entry.source {
            keys.extend(names.iter().filter(|k| !k.is_empty()));
        }
    }
    for link in [Link::Off, Link::Waiting, Link::Reading] {
        keys.push(link.text_key());
    }
    for kind in Kind::SHIPPED.into_iter().chain([Kind::Own]) {
        keys.push(kind.text_key());
    }
    for key in keys {
        for lang in [Lang::De, Lang::En] {
            assert!(crate::language::text_in(lang, key).is_some(), "{key} missing in {lang:?}");
        }
    }
}

#[test]
fn values_are_written_with_the_numbers_and_units_of_the_language() {
    let now = Instant::now();
    let state = state_of(&sample::flying(), now);
    let shown = |lang, key: &str| {
        let entry = catalog::entry(key).unwrap();
        shown_in(lang, entry, &state.read(entry, now).unwrap())
    };
    assert_eq!(shown(Lang::De, "konto"), "1.250.000 aUEC");
    assert_eq!(shown(Lang::En, "konto"), "1,250,000 aUEC");
    assert_eq!(shown(Lang::De, "zustand"), "98 %");
    assert_eq!(shown(Lang::De, "aussentemperatur"), "21,0 °C");
    assert_eq!(shown(Lang::En, "aussentemperatur"), "21.0 °C");
    assert_eq!(shown(Lang::De, "tempo"), "123 m/s");
    assert_eq!(shown(Lang::De, "g_kraft"), "6,37 g");
    assert_eq!(shown(Lang::De, "atemluft"), crate::language::t_in(Lang::De, "tm_c_ja"));
    assert_eq!(shown(Lang::En, "strom_waffen"), crate::language::t_in(Lang::En, "tm_c_an"));
}

/// A connection that answers with fixed bytes and keeps what the client writes.
struct Script {
    answer: io::Cursor<Vec<u8>>,
    written: Vec<u8>,
}

impl Read for Script {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // Small pieces, so frames and messages arrive cut in the middle.
        let n = buf.len().min(7);
        self.answer.read(&mut buf[..n])
    }
}

impl Write for Script {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn server_answer(messages: &[Vec<u8>]) -> Vec<u8> {
    let data = sample::grpc_data(messages);
    let (first, second) = data.split_at(data.len() / 3);
    let mut out = http2::frame(4, 0, 0, &[0, 3, 0, 0, 0, 100]);
    out.extend(http2::frame(1, 0x4, 1, &[0x88]));
    out.extend(http2::frame(0, 0, 1, first));
    out.extend(http2::frame(6, 0, 0, &[1, 2, 3, 4, 5, 6, 7, 8]));
    let mut padded = vec![3u8];
    padded.extend_from_slice(second);
    padded.extend_from_slice(&[0, 0, 0]);
    out.extend(http2::frame(0, 0x8, 1, &padded));
    out.extend(http2::frame(1, 0x5, 1, &[0x88]));
    out
}

#[test]
fn the_client_reads_every_message_through_cut_and_padded_frames_and_answers_settings_and_ping() {
    let messages = [sample::on_foot(), sample::flying(), sample::crash()].concat();
    let mut link = Script { answer: io::Cursor::new(server_answer(&messages)), written: Vec::new() };
    let mut got = Vec::new();
    let end = http2::call(
        &mut link,
        "127.0.0.1:2942",
        None,
        &mut |m| {
            got.push(m.to_vec());
            true
        },
        &|| true,
    )
    .unwrap();
    assert_eq!(end, End::Closed);
    assert_eq!(got, messages);
    let written = &link.written;
    assert!(written.starts_with(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"));
    let has = |needle: &[u8]| written.windows(needle.len()).any(|w| w == needle);
    assert!(has(http2::STREAM_PATH.as_bytes()));
    assert!(has(&http2::frame(4, 1, 0, &[])), "settings acknowledged");
    assert!(has(&http2::frame(6, 1, 0, &[1, 2, 3, 4, 5, 6, 7, 8])), "ping answered");
    assert!(!has(b"Trigger") && !has(b"ListTriggerable"), "no other method is ever named");
}

#[test]
fn the_client_stops_when_asked_and_refuses_compressed_or_huge_messages() {
    let messages = [sample::flying(), sample::flying()].concat();
    let mut link = Script { answer: io::Cursor::new(server_answer(&messages)), written: Vec::new() };
    let mut count = 0;
    let end = http2::call(
        &mut link,
        "127.0.0.1:2942",
        None,
        &mut |_| {
            count += 1;
            false
        },
        &|| true,
    )
    .unwrap();
    assert_eq!((end, count), (End::Stopped, 1));
    let mut messages = http2::Messages::default();
    assert!(messages.push(&[1, 0, 0, 0, 1, 0]).is_err(), "compressed");
    let mut messages = http2::Messages::default();
    let huge = (http2::MOST_MESSAGE as u32 + 1).to_be_bytes();
    assert!(messages.push(&[0, huge[0], huge[1], huge[2], huge[3]]).is_err(), "too long");
}

#[test]
fn the_client_reads_the_stream_over_a_real_connection_on_this_computer() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let messages = [sample::on_foot(), sample::flying()].concat();
    let answer = server_answer(&messages);
    let server = std::thread::spawn(move || {
        let (mut peer, _) = listener.accept().unwrap();
        let mut preface = [0u8; 24];
        peer.read_exact(&mut preface).unwrap();
        peer.write_all(&answer).unwrap();
        let _ = io::copy(&mut peer, &mut io::sink());
        preface
    });
    let mut link = TcpStream::connect(address).unwrap();
    link.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut got = 0;
    let end = http2::call(
        &mut link,
        "127.0.0.1:2942",
        None,
        &mut |_| {
            got += 1;
            true
        },
        &|| true,
    )
    .unwrap();
    assert_eq!((end, got), (End::Closed, 2));
    drop(link);
    assert_eq!(&server.join().unwrap(), b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
}

#[test]
fn the_reader_connects_only_to_this_computer_and_stays_quiet_when_turned_off() {
    assert_eq!(ADDRESS.ip(), std::net::IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_eq!(ADDRESS.port(), 2942);
    let woken = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&woken);
    let reader = Reader::start(Offer::default, || false, move || flag.store(true, Ordering::Relaxed));
    let until = Instant::now() + Duration::from_secs(3);
    while reader.link() != Link::Off && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(reader.link(), Link::Off);
    assert!(woken.load(Ordering::Relaxed));
    let (state, _) = reader.snapshot();
    assert_eq!(state.messages(), 0);
}

#[test]
fn the_reader_connects_while_allowed_and_not_while_turned_off() {
    for allowed in [false, true] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let reader = Reader::start_at(address, move || allowed, || {});
        let until = Instant::now() + Duration::from_secs(2);
        let mut came = false;
        while Instant::now() < until && !came {
            came = listener.accept().is_ok();
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(reader);
        assert_eq!(came, allowed, "allowed {allowed}");
    }
}

#[test]
fn the_last_preset_is_never_removed() {
    let odd = crate::jsonio::loads(r#"[{"art": "eigen", "name": "A", "werte": ["tempo"]}]"#).unwrap();
    let mut board = Board::of_value(Some(&odd));
    while board.presets.len() > 1 {
        assert!(board.remove(1));
    }
    assert!(!board.remove(0));
    assert_eq!(board.presets.len(), 1);
}

#[test]
fn the_sample_reader_holds_values_without_a_thread() {
    let reader = Reader::sample();
    let (state, link) = reader.snapshot();
    assert_eq!(link, Link::Reading);
    assert_eq!(state.read_key("konto", Instant::now()), Some(Reading::Whole(sample::BALANCE)));
}

#[test]
fn the_shipped_presets_are_lean_and_name_only_values_of_the_catalogue() {
    let board = Board::shipped();
    assert_eq!(board.presets.len(), Kind::SHIPPED.len());
    for preset in &board.presets {
        // The cockpit holds its four screens, the others values.
        let screens = preset.kind == Kind::Cockpit;
        let count = if screens { 4..=4 } else { 5..=14 };
        assert!(count.contains(&preset.tiles.len()), "{:?}", preset.kind);
        for tile in &preset.tiles {
            assert!(tile.entry().is_some() != screens && tile.is_screen() == screens, "{} is unknown", tile.key);
        }
        assert!(preset.overlay);
        assert!(preset.is_shipped());
    }
    let keys = |kind: Kind| kind.shipped_values().to_vec();
    for key in ["straftat", "hoheitsgebiet", "schutzzone"] {
        assert!(keys(Kind::General).contains(&key), "general: {key}");
    }
    for key in ["warn_tafel", "taeuschkoerper", "stoerer", "quantum_status", "quantum_ankunft", "quantum_ziel"] {
        assert!(keys(Kind::Flight).contains(&key), "flight: {key}");
    }
    for key in ["strahlung", "atemluft"] {
        assert!(keys(Kind::OnFoot).contains(&key), "on foot: {key}");
    }
}

/// The presets as an earlier version saved them, unchanged by the player.
fn earlier_board() -> Value {
    crate::jsonio::loads(
        r#"[{"art": "generell", "name": "", "werte": ["konto", "gesundheit", "sauerstoff", "hunger", "durst", "aussentemperatur"], "overlay": true},
            {"art": "flug", "name": "", "werte": ["tempo", "radarhoehe", "zustand", "schilde", "wasserstoff", "quantum", "g_kraft", "modus"], "overlay": true},
            {"art": "zu_fuss", "name": "", "werte": ["gesundheit", "sauerstoff", "puls", "koerpertemperatur", "aussentemperatur", "druck", "atemluft"], "overlay": true}]"#,
    )
    .expect("json")
}

#[test]
fn a_shipped_preset_saved_unchanged_gets_the_new_values_and_loses_none() {
    let board = Board::of_value(Some(&earlier_board()));
    assert_eq!(board, Board::shipped(), "every untouched preset is as shipped now");
    let Value::Array(saved) = earlier_board() else { panic!("a list") };
    for (at, kind) in [Kind::General, Kind::Flight, Kind::OnFoot].into_iter().enumerate() {
        let now = board.presets.iter().find(|p| p.kind == kind).expect("preset");
        let Some(Value::Array(values)) = saved[at].get("werte").cloned() else { panic!("values") };
        for key in values.iter().filter_map(Value::as_str) {
            assert!(now.contains(key), "{kind:?}: {key} stays");
        }
    }
}

#[test]
fn a_preset_the_player_changed_keeps_exactly_what_he_set() {
    let changed = [
        // One value more.
        r#"{"art": "generell", "name": "", "werte": ["konto", "gesundheit", "sauerstoff", "hunger", "durst", "aussentemperatur", "puls"], "overlay": true}"#,
        // One value less.
        r#"{"art": "generell", "name": "", "werte": ["konto", "gesundheit", "sauerstoff", "hunger", "durst"], "overlay": true}"#,
        // Another order.
        r#"{"art": "generell", "name": "", "werte": ["gesundheit", "konto", "sauerstoff", "hunger", "durst", "aussentemperatur"], "overlay": true}"#,
        // A tile made wider.
        r#"{"art": "generell", "name": "", "werte": ["konto:breit", "gesundheit", "sauerstoff", "hunger", "durst", "aussentemperatur"], "overlay": true}"#,
        // A name of its own.
        r#"{"art": "generell", "name": "Mein", "werte": ["konto", "gesundheit", "sauerstoff", "hunger", "durst", "aussentemperatur"], "overlay": true}"#,
        // Out of the overlay.
        r#"{"art": "generell", "name": "", "werte": ["konto", "gesundheit", "sauerstoff", "hunger", "durst", "aussentemperatur"], "overlay": false}"#,
        // An own preset with the same values.
        r#"{"art": "eigen", "name": "", "werte": ["konto", "gesundheit", "sauerstoff", "hunger", "durst", "aussentemperatur"], "overlay": true}"#,
    ];
    for text in changed {
        let saved = crate::jsonio::loads(&format!("[{text}]")).expect("json");
        let board = Board::of_value(Some(&saved));
        let Value::Array(items) = board.to_value() else { panic!("a list") };
        let Value::Array(before) = &saved else { panic!("a list") };
        assert_eq!(items[0], before[0], "{text}");
        assert!(!board.presets[0].contains("straftat"), "{text}");
    }
}

#[test]
fn the_symbol_follows_the_crimestat_and_the_jurisdiction() {
    use super::catalog::{entry, icon, icon_of};
    let crime = entry("straftat").expect("crimestat");
    assert_eq!(icon(crime), "cig-crimestat-0");
    assert_eq!(icon_of(crime, None), "cig-crimestat-0");
    for level in 0..=5 {
        assert_eq!(icon_of(crime, Some(&Reading::Whole(level))), format!("cig-crimestat-{level}"));
    }
    assert_eq!(icon_of(crime, Some(&Reading::Whole(7))), "cig-crimestat-5");
    let law = entry("hoheitsgebiet").expect("jurisdiction");
    assert_eq!(icon_of(law, Some(&Reading::Text("UEE".into()))), "cig-uee");
    assert_eq!(icon_of(law, Some(&Reading::Text("UEE Advocacy".into()))), "cig-advocacy");
    assert_eq!(icon_of(law, Some(&Reading::Text("Pyro".into()))), "landmark", "an unknown one keeps its symbol");
    // The values that take a symbol of the game, every one in the set.
    for (key, symbol) in [
        ("schutzzone", "cig-armistice"),
        ("gesundheit", "cig-health"),
        ("sauerstoff", "cig-oxygen"),
        ("hunger", "cig-hunger"),
        ("durst", "cig-thirst"),
        ("koerpertemperatur", "cig-temperature"),
        ("quantum", "cig-quantum"),
        ("quantum_status", "cig-quantum"),
        ("taeuschkoerper", "cig-countermeasures"),
        ("stoerer", "cig-countermeasures"),
        ("ort", "cig-location"),
        ("strahlung", "cig-radiation"),
        ("atemluft", "cig-suffocation"),
    ] {
        assert_eq!(icon(entry(key).expect("value")), symbol, "{key}");
    }
    for entry in CATALOG {
        let name = icon(entry);
        if name.starts_with("cig-") {
            assert!(crate::cig_icons::is_cig(name), "{}: {name}", entry.key);
        }
    }
}

#[test]
fn presets_are_saved_and_read_back_and_bad_entries_are_dropped() {
    let mut board = Board::shipped();
    board.presets[0].hide("hunger");
    board.presets[0].show("puls");
    board.presets[0].tiles[0].cells = SIZES[1].1;
    board.presets[0].tiles[1].cells = (4, 4);
    board.presets[0].tiles[2].cells = (3, 2);
    board.presets[1].move_tile(0, 3);
    board.presets[2].overlay = false;
    let own = board.add_own("Bergbau").unwrap();
    board.presets[own].show("tempo");
    let value = board.to_value();
    assert_eq!(Board::of_value(Some(&value)), board);

    let odd = crate::jsonio::loads(
        r#"[{"art": "eigen", "name": "A", "werte": ["tempo", "tempo", "gibt_es_nicht", "konto:riesig", 5,
            "puls:hoch", "durst:3x1", "druck:5x1", "hunger:3x"]},
            {"art": "unbekannt"}, 7]"#,
    )
    .unwrap();
    let read = Board::of_value(Some(&odd));
    assert_eq!(read.presets.len(), 6, "the own one and the kinds that are newer than this list");
    let keys: Vec<(&str, (u8, u8))> = read.presets[0].tiles.iter().map(|t| (t.key.as_str(), t.cells)).collect();
    assert_eq!(
        keys,
        vec![
            ("tempo", (1, 1)),
            ("konto", (1, 1)),
            ("puls", (1, 2)),
            ("durst", (3, 1)),
            ("druck", (1, 1)),
            ("hunger", (1, 1))
        ],
        "named sizes, sizes in cells, and anything else as one cell"
    );
    assert_eq!(Board::of_value(Some(&Value::str("kaputt"))), Board::shipped());
    assert_eq!(Board::of_value(None), Board::shipped());
}

#[test]
fn shipped_presets_are_reset_and_own_ones_stop_at_the_limit() {
    let mut board = Board::shipped();
    board.presets[0].hide("konto");
    board.presets[0].name = "Mein".into();
    assert!(board.reset(0));
    assert!(board.presets[0].is_shipped());
    while board.presets.len() < MOST {
        assert!(board.add_own("x").is_some());
    }
    assert_eq!(board.add_own("zu viel"), None);
    assert!(board.remove(MOST - 1));
    assert!(!board.reset(MOST - 2), "an own preset has nothing to go back to");
    let preset = Preset::shipped(Kind::Own);
    assert!(preset.tiles.is_empty());
    assert_eq!(preset.hidden().len(), CATALOG.len());
    assert!(board.presets[0].show("puls"), "a hidden value comes onto the preset");
    assert!(board.presets[0].contains("puls"));
    assert!(!board.presets[0].show("puls"), "and only once");
    assert!(!board.presets[0].show("gibt_es_nicht"));
}

#[test]
fn a_removed_shipped_preset_stays_away_until_it_is_asked_for() {
    let mut board = Board::shipped();
    let at = board.presets.iter().position(|p| p.kind == Kind::Mining).expect("mining");
    let before = board.presets[at].clone();
    assert!(board.remove(at));
    let mut read = Board::of_value(Some(&board.to_value()));
    assert_eq!(read, board);
    assert_eq!(read.missing(), [Kind::Mining], "not back by itself, offered again");
    // Taken back at its place, or fetched again at the end.
    board.insert(at, before);
    assert_eq!(board, Board::shipped());
    let back = read.add_shipped(Kind::Mining).expect("room");
    assert_eq!((back, read.add_shipped(Kind::Mining)), (read.presets.len() - 1, None), "once");
    assert!(Board::of_value(Some(&read.to_value())).missing().is_empty());
}

#[test]
fn an_update_adds_the_new_kinds_at_the_end_and_keeps_places_and_changes() {
    let saved = crate::jsonio::loads(
        r#"[{"art": "generell", "name": "", "werte": ["puls:breit"], "overlay": false},
            {"art": "flug", "name": "", "werte": ["tempo"], "overlay": true},
            {"art": "eigen", "name": "Mein", "werte": ["konto"], "overlay": true}]"#,
    )
    .expect("json");
    let board = Board::of_value(Some(&saved));
    let kinds: Vec<Kind> = board.presets.iter().map(|p| p.kind).collect();
    let later = [Kind::Ground, Kind::Combat, Kind::Travel, Kind::Mining, Kind::Cockpit];
    assert_eq!(kinds[..3], [Kind::General, Kind::Flight, Kind::Own], "in their places; the one on foot is not added");
    assert_eq!(kinds[3..], later);
    let (Value::Array(now), Value::Array(before)) = (board.to_value(), saved) else { panic!("lists") };
    assert_eq!(now[..3], before[..], "unchanged");
}

#[test]
fn moving_a_preset_keeps_the_chosen_tab_on_its_preset() {
    use super::board::{place_after_insertion, place_after_move, place_after_removal};
    let n = Kind::SHIPPED.len();
    for from in 0..n {
        for to in 0..n {
            for chosen in 0..n {
                let mut board = Board::shipped();
                let kind = board.presets[chosen].kind;
                assert_eq!(board.move_preset(from, to), from != to);
                assert_eq!(board.presets[place_after_move(chosen, from, to)].kind, kind, "{from} {to} {chosen}");
            }
        }
    }
    assert!(!Board::shipped().move_preset(0, n));
    for (place, at) in [(0, 2), (3, 2)] {
        assert_eq!(place_after_insertion(place_after_removal(place, at), at), place);
    }
    assert_eq!((place_after_removal(2, 2), place_after_removal(0, 0)), (1, 0));
}

#[test]
fn every_seat_has_its_preset_and_falls_back_to_the_flight_preset() {
    use crate::streamdeck::DevicePage as P;
    let mut board = Board::shipped();
    let kind = |board: &Board, page| board.preset_for_seat(page).map(|at| board.presets[at].kind);
    let own = [
        (P::Flight, Kind::Flight),
        (P::Vehicle, Kind::Ground),
        (P::Turret, Kind::Combat),
        (P::Mining, Kind::Mining),
        (P::Back, Kind::OnFoot),
    ];
    for (page, wanted) in own {
        assert_eq!(kind(&board, page), Some(wanted), "{page:?}");
    }
    board.presets.retain(|p| matches!(p.kind, Kind::General | Kind::Flight));
    assert_eq!(kind(&board, P::Vehicle), Some(Kind::Flight));
    assert_eq!(kind(&board, P::Back), None);
}

#[test]
fn the_stream_deck_gets_every_value_sent_short_and_nothing_without_telemetry() {
    let now = Instant::now();
    let state = state_of(&sample::flying(), now);
    let limits = super::warnings::Limits::default();
    let value = crate::streamdeck::telemetry_value(&state, now, Lang::De, &limits);
    // 1.25 million is written with one decimal, rounded half to even: 1,2M.
    assert_eq!(value["konto"]["kurz"], "1,2M");
    assert_eq!(value["konto"]["wert"], "1.250.000 aUEC");
    assert_eq!(value["zustand"]["anteil"].as_f64().map(|v| (v * 100.0).round()), Some(98.0));
    assert!(value["konto"]["anteil"].is_null());
    assert!(value.get("hoehe").is_none(), "what the game does not send is left out");
    assert!(crate::streamdeck::telemetry_value(&State::default(), now, Lang::De, &limits).is_null());
    // A supply carries its level, a value with a good middle its scale; the plugin reads both back.
    assert_eq!(value["zustand"]["stufe"], "akzent");
    assert!(value["konto"]["stufe"].is_null() && value["konto"]["skala"].is_null());
    let fields = serde_json::json!({ crate::streamdeck::FIELD_TELEMETRY: value.clone() });
    let deck = &crate::streamdeck::State { rev: 1, fields: fields.as_object().unwrap().clone() };
    use super::look::Tone;
    use crate::streamdeck::{TelemetryGauge, telemetry_gauge};
    assert_eq!(telemetry_gauge(deck, "zustand"), Some(TelemetryGauge::Level(Tone::Accent)));
    let Some(TelemetryGauge::Scale { at, stops }) = telemetry_gauge(deck, "druck") else { panic!("pressure scale") };
    assert!((at - 0.5).abs() < 1e-3, "1 atm stands in the middle: {at}");
    assert_eq!(stops.first().map(|s| s.1), Some(Tone::Red));
    assert_eq!(telemetry_gauge(deck, "konto"), None);
    // The heading carries its direction; the compass writes both.
    assert_eq!(value["kurs"]["richtung"], "NW");
    assert_eq!(value["kompass"]["wert"], "332° NW");
    assert!(value["tempo"]["richtung"].is_null());
    assert_eq!(crate::streamdeck::telemetry_direction(deck, "kompass").as_deref(), Some("NW"));
    let hungry = state_of(&sample::on_foot_with(100.0, 15.0, 64.0), now);
    let value = crate::streamdeck::telemetry_value(&hungry, now, Lang::De, &limits);
    assert_eq!(value["hunger"]["stufe"], "orange");
    assert_eq!(crate::streamdeck::turned(0, -1, 3), 2);
    assert_eq!(crate::streamdeck::turned(2, 1, 3), 0);
    assert_eq!(crate::streamdeck::turned(1, 7, 3), 2);
    assert_eq!(crate::streamdeck::turned(5, 1, 0), 0);
}

#[test]
fn every_value_says_what_it_shows_whether_live_sends_it_and_has_an_example() {
    for entry in CATALOG {
        for lang in [Lang::De, Lang::En] {
            let help = crate::language::text_in(lang, &entry.help_key());
            assert!(help.is_some_and(|text| text.trim().len() > 8), "{} has no sentence in {lang:?}", entry.key);
            assert!(crate::language::text_in(lang, entry.live().text_key()).is_some(), "{}", entry.key);
            let example = catalog::short_in(lang, entry, &catalog::usual(entry));
            assert!(!example.trim().is_empty(), "{} has no example in {lang:?}", entry.key);
        }
    }
    // What 5.0 brings is what the stream of LIVE does not carry: the sentence follows the data, not a list.
    let now = Instant::now();
    let live = state_of(&sample::flying_live(), now);
    let ptu = state_of(&sample::flying(), now);
    for entry in CATALOG {
        if entry.live() == catalog::Live::From5_0 {
            assert_eq!(live.read(entry, now), None, "{} is in LIVE", entry.key);
            assert!(ptu.read(entry, now).is_some(), "{} is not in the PTU", entry.key);
        }
    }
    for key in ["schilde", "schild_schwaechste", "schild_seiten", "zustand", "modus", "modus_bereit", "quantum"] {
        assert_eq!(catalog::entry(key).unwrap().live(), catalog::Live::From5_0, "{key}");
    }
    assert_eq!(catalog::entry("konto").unwrap().live(), catalog::Live::Sends);
    // Compared with the game in 5.0.0 LIVE: the place, the territory and the name of the player.
    for key in ["ort", "hoheitsgebiet", "spielername"] {
        assert_eq!(catalog::entry(key).unwrap().live(), catalog::Live::Sends, "{key}");
    }
    for key in ["hunger", "durst", "strahlung", "straftat"] {
        assert_ne!(
            catalog::entry(key).unwrap().live(),
            catalog::Live::Sends,
            "{key} is not compared with the game yet"
        );
    }
    assert_eq!(catalog::entry("hunger").unwrap().live(), catalog::Live::Unchecked);
}

/// The four sides of a shield come in the order of `VehicleShields.faces` (front, back, left, right); a ship that
/// sends fewer sides has no value for the missing ones, and LIVE without shields has none at all.
#[test]
fn the_four_sides_of_the_shield_are_read_from_the_faces_in_order() {
    let now = Instant::now();
    let shields = Writer::new().float(1, 0.7).float(2, 0.9).float(2, 0.8).float(2, 0.6).float(2, 0.4);
    let ship = Writer::new().text(2, "SHIP").message(10, shields);
    let four = Writer::new().message(3, Writer::new().message(2, ship)).finish();
    let state = state_of(&[four], now);
    for (key, want) in [("schild_vorn", 0.9), ("schild_hinten", 0.8), ("schild_links", 0.6), ("schild_rechts", 0.4)] {
        assert!((number(&state, key, now) - want).abs() < 0.001, "{key}");
    }
    assert!((number(&state, "schild_schwaechste", now) - 0.4).abs() < 0.001);
    let shields = Writer::new().float(1, 0.7).float(2, 0.9).float(2, 0.8);
    let ship = Writer::new().text(2, "SHIP").message(10, shields);
    let two = state_of(&[Writer::new().message(3, Writer::new().message(2, ship)).finish()], now);
    assert!((number(&two, "schild_hinten", now) - 0.8).abs() < 0.001);
    assert_eq!(two.read_key("schild_links", now), None, "a side the game does not send is no zero");
    let live = state_of(&sample::flying_live(), now);
    assert_eq!(live.read_key("schild_vorn", now), None);
}

/// The location is a path of names: its place is the last name, and the short form of a tile or a key is that place
/// without its filler words while the whole stays the path.
#[test]
fn a_path_of_names_shows_its_last_name_and_the_short_form_leaves_filler_words_out() {
    let entry = catalog::entry("ort").unwrap();
    let path = Reading::Text("Nyx System › Nyx › People's Service Station Alpha".into());
    assert_eq!(catalog::place_of(entry, &path).as_deref(), Some("People's Service Station Alpha"));
    assert_eq!(catalog::place_of(entry, &Reading::Text("Stanton".into())).as_deref(), Some("Stanton"));
    assert_eq!(catalog::place_of(entry, &Reading::Text(String::new())), None, "no name, no place");
    let other = catalog::entry("hersteller").unwrap();
    assert_eq!(catalog::place_of(other, &Reading::Text("A › B".into())), None, "only a path of names splits");
    for lang in [Lang::De, Lang::En] {
        assert_eq!(catalog::short_in(lang, entry, &path), "People's Station Alpha");
        assert_eq!(shown_in(lang, entry, &path), "Nyx System › Nyx › People's Service Station Alpha");
        assert_eq!(catalog::short_in(lang, other, &Reading::Text("A › B".into())), "A › B");
    }
}

/// The forms of a place name run from the whole to the shortest; the last word that tells stations apart stays.
#[test]
fn the_forms_of_a_place_name_get_shorter_and_keep_the_last_word() {
    assert_eq!(catalog::place_forms("Lorville"), ["Lorville"]);
    assert_eq!(
        catalog::place_forms("People's Service Station Alpha"),
        ["People's Service Station Alpha", "People's Station Alpha"]
    );
    assert_eq!(
        catalog::place_forms("HUR-L3 Thundering Express Station"),
        ["HUR-L3 Thundering Express Station", "HUR-L3"]
    );
    assert_eq!(
        catalog::place_forms("Shubin Processing Facility SPMC-10"),
        ["Shubin Processing Facility SPMC-10", "Shubin Facility SPMC-10"]
    );
    assert_eq!(catalog::place_forms("Lazarus Transport Hub Tithonus-III")[1], "Lazarus Hub Tithonus-III");
    // The longest names of the list of places.
    for (name, forms) in [
        ("Dupree Industrial Manufacturing Facility", vec!["Dupree Industrial Facility"]),
        ("Greycat Stanton IV Production Complex-A", vec!["Greycat Stanton IV Complex-A"]),
        ("Covalex Distribution Centre S1DC06", vec!["Covalex Distribution S1DC06"]),
        ("Stanton-Pyro Jump Point Wreck Site", vec![]),
        ("Shubin Processing Facility SPAL-21", vec!["Shubin Facility SPAL-21"]),
        ("MIC-L1 Shallow Frontier Station", vec!["MIC-L1"]),
        ("Rayari Cantwell Research Outpost", vec!["Rayari Cantwell Outpost"]),
        ("Empire Health Services Medstation", vec![]),
    ] {
        assert_eq!(catalog::place_forms(name)[1..], forms, "{name}");
    }
    for name in ["Covalex Distribution Centre S4DC05", "Greycat Stanton IV Production Complex-A"] {
        let forms = catalog::place_forms(name);
        let last = name.split(' ').next_back().unwrap();
        assert!(forms.iter().all(|f| f.ends_with(last)), "{forms:?}");
        assert!(forms.windows(2).all(|w| w[1].chars().count() < w[0].chars().count()), "{forms:?}");
    }
}

#[test]
fn party_radar_clears_before_publication_without_losing_hit_or_missile() {
    let packet = |level| {
        let lamps = Writer::new().int(9, level).int(10, level).int(7, level);
        let vehicle = Writer::new().text(2, "A").message(7, lamps);
        Writer::new().message(3, Writer::new().message(2, vehicle)).finish()
    };
    let mut state = State::default();
    let mut since = Instant::now();
    let lit = since + Duration::from_millis(10);
    let dark = lit + Duration::from_millis(50);
    state.take(&packet(3), lit);
    assert_eq!(state.party_vehicle_alerts(since, lit), [true; 3]);
    state.take(&packet(1), dark);
    assert_eq!(state.take_party_vehicle_alerts(&mut since, dark), [true, true, false]);
    assert_eq!(state.take_party_vehicle_alerts(&mut since, dark), [false; 3]);
}

#[test]
fn party_vehicle_alerts_capture_brief_independent_incoming_lamps() {
    let packet = |class: &str, hit, missile, radar| {
        let lamps = Writer::new().int(9, hit).int(10, missile).int(7, radar);
        let vehicle = Writer::new().text(2, class).message(7, lamps);
        Writer::new().message(3, Writer::new().message(2, vehicle)).finish()
    };
    let start = Instant::now();
    let tick = |millis| start + Duration::from_millis(millis);
    let mut state = State::default();
    state.take(&packet("A", 3, 5, 1), tick(10));
    state.take(&packet("A", 1, 2, 4), tick(100));
    assert_eq!(state.party_vehicle_alerts(start, tick(200)), [true, true, true]);
    assert_eq!(state.party_vehicle_alerts(tick(50), tick(200)), [false, false, true]);
    let mut since = tick(50);
    assert_eq!(state.take_party_vehicle_alerts(&mut since, tick(200)), [false, false, true]);
    assert_eq!(since, tick(100));
    assert_eq!(state.take_party_vehicle_alerts(&mut since, tick(210)), [false; 3]);
    // A grant newer than the snapshot must keep its own boundary.
    let mut grant = tick(150);
    assert_eq!(state.take_party_vehicle_alerts(&mut grant, tick(210)), [false; 3]);
    assert_eq!(grant, tick(150));
    assert_eq!(state.party_vehicle_alerts(start, tick(2000)), [false; 3]);
    state.take(&packet("B", 2, 1, 6), tick(2200));
    assert_eq!(state.party_vehicle_alerts(start, tick(2200)), [false, false, true]);
    state.take(&packet("C", 1, 2, 1), tick(2250));
    assert_eq!(state.party_vehicle_alerts(start, tick(2250)), [false; 3]);

    // A missile flashes 20 ms after publishing. Fresh unlit frames keep arriving
    // while the UI misses the nominal three-second publish deadline.
    state.take(&packet("C", 1, 5, 1), tick(2270));
    for elapsed in (2300..=5300).step_by(100) {
        state.take(&packet("C", 1, 1, 1), tick(elapsed));
    }
    since = tick(2250);
    assert_eq!(state.take_party_vehicle_alerts(&mut since, tick(5350)), [false, true, false]);
    assert_eq!(since, tick(5300));
    // The next SDK frame can arrive between cloning the snapshot and publishing it.
    state.take(&packet("C", 3, 1, 1), tick(5320));
    assert_eq!(state.take_party_vehicle_alerts(&mut since, tick(5360)), [true, false, false]);
    // A new membership, or the next publish in this membership, excludes that flash.
    assert_eq!(state.party_vehicle_alerts(tick(2300), tick(5350)), [true, false, false]);
    assert_eq!(state.party_vehicle_alerts(tick(5350), tick(5400)), [false; 3]);
    for elapsed in (5400..=14000).step_by(100) {
        state.take(&packet("C", 1, 1, 1), tick(elapsed));
    }
    assert_eq!(state.party_vehicle_alerts(tick(2250), tick(14000)), [false; 3]);
}

#[test]
fn the_ten_warning_lamps_are_one_value_with_the_state_of_each() {
    let now = Instant::now();
    let flying = state_of(&sample::flying(), now);
    let reading = flying.read_key("warn_tafel", now).expect("the board of lamps");
    // The sample lights the weapons small and puts the coolers and the quantum drive out.
    assert_eq!(reading, Reading::Text("1411221111".into()));
    let Reading::Text(codes) = &reading else { unreachable!() };
    assert_eq!(catalog::lamp_states(codes), [1, 4, 1, 1, 2, 2, 1, 1, 1, 1]);
    let entry = catalog::entry("warn_tafel").unwrap();
    assert_eq!(shown_in(Lang::De, entry, &reading), "1 von 10 an");
    assert_eq!(shown_in(Lang::En, entry, &Reading::Text("1111111111".into())), "All quiet");
    // Each lamp stays a value of its own, as the Stream Deck reads them.
    assert_eq!(flying.read_key("warn_wpn", now), Some(Reading::Choice("tm_c_klein_an")));
    // Without a ship no lamp is sent, and then the board is no value.
    let on_foot = state_of(&sample::on_foot(), now);
    assert_eq!(on_foot.read_key("warn_tafel", now), None);
}

fn secret() -> Passphrase {
    Passphrase::new("open-sesame").expect("takes it")
}

fn holds(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn the_call_carries_the_passphrase_only_where_there_is_one() {
    let without = http2::opening("127.0.0.1:2942", None);
    assert!(!holds(&without, b"authorization") && !holds(&without, b"Bearer"));
    let with = http2::opening("127.0.0.1:2942", Some(&secret()));
    assert!(holds(&with, b"\x10\x0dauthorization\x12Bearer open-sesame"));
    // The longest one: its length no longer fits the first byte (135 = 127 + 8).
    let long = Passphrase::new(&"k".repeat(128)).expect("takes it");
    let with = http2::opening("127.0.0.1:2942", Some(&long));
    assert!(holds(&with, format!("authorization\x7f\x08Bearer {}", "k".repeat(128)).as_bytes()));
    // The call itself sends what `opening` builds.
    let mut link = Script { answer: io::Cursor::new(Vec::new()), written: Vec::new() };
    http2::call(&mut link, "127.0.0.1:2942", Some(&secret()), &mut |_| true, &|| true).unwrap();
    assert!(holds(&link.written, b"Bearer open-sesame"));
}

#[test]
fn a_refusal_for_the_credentials_is_told_apart_from_a_closed_stream() {
    // ":status 200" from the fixed table, then the fields with literal names, plain or in the Huffman code.
    let plain = |status: &str| {
        let mut block = vec![0x88, 0x00, 11];
        block.extend_from_slice(b"grpc-status");
        block.push(status.len() as u8);
        block.extend_from_slice(status.as_bytes());
        block
    };
    let coded: Vec<u8> = vec![0x88, 0x40, 0x88, 0x9a, 0xca, 0xc8, 0xb2, 0x12, 0x34, 0xda, 0x8f, 0x82, 0x0b, 0x9f];
    let end = |flags: u8, block: Vec<u8>| {
        let mut link = Script { answer: io::Cursor::new(http2::frame(1, flags, 1, &block)), written: Vec::new() };
        http2::call(&mut link, "127.0.0.1:2942", None, &mut |_| true, &|| true).unwrap()
    };
    assert_eq!(end(0x5, plain("16")), End::Unauthenticated);
    assert_eq!(end(0x5, coded), End::Unauthenticated);
    let mut padded = vec![2];
    padded.extend(plain("16"));
    padded.extend([0, 0]);
    assert_eq!(end(0xD, padded), End::Unauthenticated);
    // The two other answers of the game that mean "wait": the lockout (8) and no passphrase yet (14).
    assert_eq!(end(0x5, plain("8")), End::Locked);
    assert_eq!(end(0x5, plain("14")), End::NotReady);
    let coded_status = |value: &[u8]| {
        let mut block =
            vec![0x88, 0x40, 0x88, 0x9a, 0xca, 0xc8, 0xb2, 0x12, 0x34, 0xda, 0x8f, 0x80 | value.len() as u8];
        block.extend_from_slice(value);
        block
    };
    assert_eq!(end(0x5, coded_status(&[0x7b])), End::Locked);
    assert_eq!(end(0x5, coded_status(&[0x0b, 0x5f])), End::NotReady);
    assert_eq!(end(0x5, plain("13")), End::Closed);
    assert_eq!(end(0x5, plain("0")), End::Closed);
    assert_eq!(end(0x5, vec![0x88]), End::Closed);
    assert_eq!(end(0x5, vec![0x00, 0x7f]), End::Closed, "a cut block");
    // The HTTP status itself, as a literal with the name of the fixed table, plain or coded, open or ended.
    assert_eq!(end(0x4, vec![0x08, 3, b'4', b'0', b'1']), End::Unauthenticated);
    assert_eq!(end(0x5, vec![0x48, 0x83, 0x68, 0x0C, 0xFF]), End::Unauthenticated);
    assert_eq!(end(0x5, vec![0x48, 0x82, 0x68, 0x01]), End::Unauthenticated);
    assert_eq!(end(0x5, vec![0x08, 3, b'5', b'0', b'3']), End::Closed);
}

#[test]
fn a_retry_after_a_refusal_by_the_game_doubles_up_to_thirty_seconds_with_a_fifth_of_chance() {
    let mut backoff = Backoff::new();
    let bases = [1u64, 2, 4, 8, 16, 30, 30];
    for base in bases {
        // The least is the base itself, the most a fifth above it, never over thirty seconds.
        let mut least = backoff;
        let mut most = backoff;
        assert_eq!(least.next(0.0), Duration::from_secs(base));
        assert_eq!(most.next(1.0), Duration::from_secs_f64((base as f64 * 1.2).min(30.0)));
        backoff.next(0.5);
    }
    let mut again = Backoff::new();
    again.next(0.0);
    assert_eq!(Backoff::new(), Backoff { base: Backoff::FIRST }, "a fresh one starts at a second");
    assert_ne!(again, Backoff::new());
    // The lockout of the game lasts up to a second: no try comes sooner.
    for _ in 0..50 {
        assert!(Backoff::new().next(unit_random()) >= Duration::from_secs(1));
        assert!((0.0..1.0).contains(&unit_random()));
    }
}

#[test]
fn the_other_statuses_of_the_game_have_their_own_words() {
    assert_eq!(Link::Locked.text_key(), "tm_status_gesperrt");
    assert_eq!(Link::NoPassphraseYet.text_key(), "tm_status_kennwort_noch_keins");
    for link in [Link::Locked, Link::NoPassphraseYet] {
        assert!(link.looks_again(), "{link:?}: the reader goes on trying");
        let (de, en) =
            (crate::language::text_in(Lang::De, link.text_key()), crate::language::text_in(Lang::En, link.text_key()));
        assert!(
            de.is_some_and(|text| !text.is_empty()) && en.is_some_and(|text| !text.is_empty()) && de != en,
            "{link:?}"
        );
    }
}

#[test]
fn a_passphrase_the_game_refused_is_not_sent_again_until_the_offer_changes() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let server = std::thread::spawn(move || {
        // Every connection is counted; one that sends a call is refused.
        for stream in listener.incoming() {
            let Ok(mut peer) = stream else { break };
            peer.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            let mut preface = [0u8; 24];
            if peer.read_exact(&mut preface).is_ok() {
                counted.fetch_add(1, Ordering::Relaxed);
                let mut block = vec![0x88, 0x00, 11];
                block.extend_from_slice(b"grpc-status\x0216");
                let _ = peer.write_all(&http2::frame(1, 0x5, 1, &block));
                let _ = io::copy(&mut peer, &mut io::sink());
            }
        }
    });
    let offered = Arc::new(Mutex::new("pass-one"));
    let current = Arc::clone(&offered);
    let key = move || Offer { passphrase: Passphrase::new(&current.lock().unwrap()), ..Offer::default() };
    let reader = Reader::spawn(address, Box::new(key), || true, || {}, None);
    let wait_for = |wanted: usize| {
        let until = Instant::now() + Duration::from_secs(5);
        while calls.load(Ordering::Relaxed) < wanted && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait_for(1);
    assert_eq!(reader.link(), Link::WrongPassphrase);
    // More than two rounds of waiting later the same passphrase has still been sent once.
    std::thread::sleep(RETRY * 2 + Duration::from_millis(500));
    assert_eq!(calls.load(Ordering::Relaxed), 1, "the same refused passphrase is not tried again");
    *offered.lock().unwrap() = "pass-two";
    wait_for(2);
    assert_eq!(calls.load(Ordering::Relaxed), 2, "a new one is tried at once");
    drop(reader);
    drop(std::net::TcpStream::connect(address));
    let _ = server;
}

#[test]
fn the_reader_says_that_the_game_refuses_and_asks_for_the_passphrase_each_time() {
    for (has, wanted) in [(false, Link::NoPassphrase), (true, Link::WrongPassphrase)] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut block = vec![0x88, 0x00, 11];
            block.extend_from_slice(b"grpc-status\x0216");
            let mut preface = [0u8; 24];
            peer.read_exact(&mut preface).unwrap();
            peer.write_all(&http2::frame(1, 0x5, 1, &block)).unwrap();
            let _ = io::copy(&mut peer, &mut io::sink());
        });
        let asked = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&asked);
        let key = move || {
            flag.store(true, Ordering::Relaxed);
            Offer { passphrase: has.then(secret), ..Offer::default() }
        };
        let reader = Reader::spawn(address, Box::new(key), || true, || {}, None);
        let until = Instant::now() + Duration::from_secs(5);
        while reader.link() != wanted && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(reader.link(), wanted);
        assert!(asked.load(Ordering::Relaxed) && wanted.looks_again());
        let (state, link) = reader.snapshot();
        assert!(!format!("{state:?} {link:?}").contains("sesame"));
        drop(reader);
        server.join().unwrap();
    }
}

#[test]
fn after_a_refusal_the_passphrase_is_read_anew_and_sent() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for wanted in [&b"Bearer pass-one"[..], &b"Bearer pass-"[..]] {
            let (mut peer, _) = listener.accept().unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut sent = Vec::new();
            let mut part = [0u8; 4096];
            // The whole opening ends with the two window updates; the request frame stands before them.
            while !holds(&sent, wanted) {
                let n = peer.read(&mut part).unwrap();
                assert!(n > 0, "closed before the passphrase came");
                sent.extend_from_slice(&part[..n]);
            }
            let mut block = vec![0x88, 0x00, 11];
            block.extend_from_slice(b"grpc-status\x0216");
            peer.write_all(&http2::frame(1, 0x5, 1, &block)).unwrap();
            let _ = io::copy(&mut peer, &mut io::sink());
            seen.push(sent);
        }
        seen
    });
    let times = std::sync::atomic::AtomicUsize::new(0);
    let key = move || {
        let value = if times.fetch_add(1, Ordering::Relaxed) == 0 { "pass-one" } else { "pass-two" };
        Offer { passphrase: Passphrase::new(value), ..Offer::default() }
    };
    let reader = Reader::spawn(address, Box::new(key), || true, || {}, None);
    let seen = server.join().unwrap();
    drop(reader);
    assert!(holds(&seen[1], b"Bearer pass-two"), "the new one went out");
}

#[test]
fn star_chart_remembers_quantum_travel_between_reads() {
    let reader = Reader::quiet(Link::Reading);
    let now = Instant::now();
    for status in [4, 5] {
        let quantum = Writer::new().int(1, status);
        let frame = Writer::new().message(3, Writer::new().message(2, Writer::new().message(13, quantum))).finish();
        reader.shared.lock().unwrap().state.take(&frame, now);
    }
    let location = reader.chart_location();
    assert!(!location.travelling);
    assert_eq!(location.last_travel, Some(now));
    set_link(&reader.shared, Link::Waiting);
    assert_eq!(reader.chart_location().last_travel, Some(now));
}

/// The new fields of 5.0 come out of a message with the field numbers of `telemetry.proto`.
#[test]
fn the_new_fields_of_5_0_come_out_of_the_message() {
    let now = Instant::now();
    let state = state_of(&sample::flying(), now);
    let text = |key: &str| match state.read_key(key, now) {
        Some(Reading::Text(text)) => text,
        other => panic!("{key}: {other:?}"),
    };
    assert_eq!(state.read_key("arbeitsmodus", now), Some(Reading::Choice("tm_c_am_flug")));
    assert_eq!(text("ort"), "Stanton › Hurston › Lorville");
    assert_eq!(text("hoheitsgebiet"), "Hurston Dynamics");
    assert_eq!(state.read_key("schutzzone", now), Some(Reading::Flag(true)));
    assert_eq!(state.read_key("straftat", now), Some(Reading::Whole(1)));
    assert_eq!(text("spielername"), "Pilot_Example");
    assert_eq!(state.read_key("quantum_status", now), Some(Reading::Choice("tm_c_q_reise")));
    assert!((number(&state, "quantum_aufladen", now) - 1.0).abs() < 0.001);
    assert!((number(&state, "quantum_kalibrierung", now) - 0.5).abs() < 0.001);
    assert_eq!(text("quantum_ziel"), "Crusader");
    assert!((number(&state, "quantum_ankunft", now) - 95.0).abs() < 0.001);
    assert!((number(&state, "quantum_strecke", now) - 12_500_000.0).abs() < 0.5);
    assert_eq!(text("auftrag"), "Cargo run");
    assert_eq!(text("auftrag_geber"), "Covalex");
    assert_eq!(text("auftrag_ziel"), "Deliver the boxes");
    assert_eq!(text("auftrag_fortschritt"), "2/5");
    assert!(number(&state, "auftrag_restzeit", now) > 3600.0);
    assert_eq!(state.read_key("spielzustand", now), Some(Reading::Choice("tm_c_spiel_im_spiel")));
    assert_eq!(text("spielmodus"), "SC_Default");
    assert_eq!(state.read_key("menue_offen", now), Some(Reading::Flag(false)));
    assert!((number(&state, "fps", now) - 61.0).abs() < 0.001);
    assert!((number(&state, "grafikzeit", now) - 12.3).abs() < 0.001);
    assert_eq!(state.read_key("vram", now), Some(Reading::Whole(7_800)));
    assert!((number(&state, "ping", now) - 38.5).abs() < 0.001);
    assert_eq!(state.read_key("netz_empfang", now), Some(Reading::Whole(480_000)));
    assert!((number(&state, "server_fps", now) - 28.0).abs() < 0.001);
    assert_eq!(state.read_key("server_ruckler", now), Some(Reading::Whole(2)));
    assert_eq!(text("shard"), "ptu_use1b_13459838_010");
    // The old values stay what they were beside the new ones.
    assert_eq!(state.read_key("fortbewegung", now), Some(Reading::Choice("tm_c_sitzend")));
    assert_eq!(state.read_key("konto", now), Some(Reading::Whole(sample::BALANCE)));
}

/// What LIVE does not send is not there: no CrimeStat of 0, no place, no contract, no game group. And a stream of 5.0
/// that leaves the new messages out (on foot, no contract) has no value for them either.
#[test]
fn the_new_fields_are_missing_and_not_zero_where_the_game_sends_none() {
    let now = Instant::now();
    let new = [
        "arbeitsmodus",
        "ort",
        "hoheitsgebiet",
        "schutzzone",
        "straftat",
        "spielername",
        "quantum_status",
        "quantum_aufladen",
        "quantum_ankunft",
        "quantum_strecke",
        "auftrag",
        "auftrag_fortschritt",
        "auftrag_restzeit",
        "spielzustand",
        "menue_offen",
        "fps",
        "vram",
        "ping",
    ];
    for messages in [sample::flying_live(), sample::on_foot()] {
        let state = state_of(&messages, now);
        for key in new {
            assert_eq!(state.read_key(key, now), None, "{key}");
        }
    }
    // 5.0 with a header and next to nothing: CrimeStat 0 is a value there, a missing health or height is not.
    let header = Writer::new().int(1, 1);
    let actor = Writer::new().message(2, Writer::new().int(1, 1));
    let ship = Writer::new().text(2, "SHIP").message(8, Writer::new().message(3, Writer::new().float(1, 10.0)));
    let bare = Writer::new().message(1, header).message(3, Writer::new().message(2, ship)).message(6, actor).finish();
    let state = state_of(&[bare], now);
    assert_eq!(state.read_key("straftat", now), Some(Reading::Whole(0)));
    for key in ["zustand", "quantum", "hoehe", "quantum_status", "quantum_aufladen", "ort", "auftrag"] {
        assert_eq!(state.read_key(key, now), None, "{key} not sent by 5.0");
    }
    // 5.0 writes a health of 0 where the ship has none left.
    let wreck = Writer::new()
        .message(1, Writer::new().int(1, 2))
        .message(3, Writer::new().message(2, Writer::new().float(11, 0.0)))
        .finish();
    assert_eq!(state_of(&[wreck], now).read_key("zustand", now), Some(Reading::Number(0.0)));
}

#[test]
fn times_distances_and_rates_of_5_0_are_written_for_people() {
    let now = Instant::now();
    let state = state_of(&sample::flying(), now);
    let shown = |key: &str| {
        let entry = catalog::entry(key).unwrap();
        shown_in(Lang::De, entry, &state.read(entry, now).unwrap())
    };
    assert_eq!(shown("quantum_ankunft"), "1:35 min");
    assert_eq!(shown("quantum_strecke"), "12.500 km");
    assert_eq!(shown("ping"), "38,5 ms");
    assert_eq!(shown("paketverlust"), "0,4 %");
    assert_eq!(shown("fps"), "61 FPS");
    assert_eq!(shown("vram"), "7.800 MB");
    assert_eq!(shown("netz_empfang"), "480 kbit/s");
}

/// An actor frame as the game sends it: the revision of the tracked contract, with details only when they changed.
fn contract_frame(revision: i64, title: Option<&str>) -> Vec<u8> {
    let mut contract = Writer::new().int(1, revision);
    if let Some(title) = title {
        contract = contract.message(2, Writer::new().text(2, title).text(3, "Covalex"));
    }
    Writer::new().message(6, Writer::new().message(2, Writer::new().message(7, contract))).finish()
}

fn title_of(state: &State, now: Instant) -> Option<Reading> {
    state.read_key("auftrag", now)
}

#[test]
fn the_tracked_contract_stays_while_the_game_sends_only_its_revision() {
    let now = Instant::now();
    let mut state = State::default();
    assert!(state.take(&contract_frame(1, Some("Cargo run")), now));
    assert!(state.take(&contract_frame(1, None), now));
    assert_eq!(title_of(&state, now), Some(Reading::Text("Cargo run".into())));
    assert_eq!(state.read_key("auftrag_geber", now), Some(Reading::Text("Covalex".into())));
    // New details replace the old ones.
    assert!(state.take(&contract_frame(2, Some("Bounty")), now));
    assert!(state.take(&contract_frame(2, None), now));
    assert_eq!(title_of(&state, now), Some(Reading::Text("Bounty".into())));
    // Another revision without details: the game dropped or changed it, the old text must not stay.
    assert!(state.take(&contract_frame(3, None), now));
    assert_eq!(title_of(&state, now), None);
    // Details again, then no contract at all.
    assert!(state.take(&contract_frame(4, Some("Haul")), now));
    let no_contract = Writer::new().message(6, Writer::new().message(2, Writer::new().int(1, 0))).finish();
    assert!(state.take(&no_contract, now));
    assert_eq!(title_of(&state, now), None);
    // The memory follows the freshness of the group: a stale frame shows no contract.
    assert!(state.take(&contract_frame(5, Some("Haul")), now));
    assert_eq!(title_of(&state, now + FRESH + Duration::from_millis(1)), None);
}

#[test]
fn the_shard_is_the_name_where_the_game_sends_one_else_the_id() {
    let now = Instant::now();
    let frame = |debug: Writer| Writer::new().message(9, Writer::new().message(5, debug)).finish();
    let mut state = State::default();
    state.take(&frame(Writer::new().text(10, "ptu_use1b_13459838_010")), now);
    assert_eq!(state.read_key("shard", now), Some(Reading::Text("ptu_use1b_13459838_010".into())));
    state.take(&frame(Writer::new().text(10, "ptu_use1b_13459838_010").text(11, "Name")), now);
    assert_eq!(state.read_key("shard", now), Some(Reading::Text("Name".into())));
    assert!(state.has_debug(now));
    assert!(!State::default().has_debug(now));
}

/// The universe time comes from field 9.5.9 (milliseconds since 1970) and stands as date and time of the game, the
/// same in both languages; it is a value to pick, in no preset.
#[test]
fn the_universe_time_is_the_date_and_time_of_the_game() {
    let now = Instant::now();
    let frame = |millis: i64| Writer::new().message(9, Writer::new().message(5, Writer::new().int(9, millis))).finish();
    let mut state = State::default();
    state.take(&frame(32_244_566_100_000), now);
    assert_eq!(state.read_key("universumszeit", now), Some(Reading::Whole(32_244_566_100_000)));
    let entry = catalog::entry("universumszeit").unwrap();
    let shown = |millis: i64| shown_in(Lang::En, entry, &Reading::Whole(millis));
    for lang in [Lang::De, Lang::En] {
        assert_eq!(shown_in(lang, entry, &Reading::Whole(32_244_566_100_000)), "2991-10-15 23:55");
    }
    assert_eq!(shown(0), "1970-01-01 00:00");
    assert_eq!(shown(951_825_600_000), "2000-02-29 12:00", "a leap day");
    assert_eq!(shown(-60_000), "1969-12-31 23:59", "a moment before 1970");
    assert_eq!(catalog::icon_of(entry, None), "calendar-clock");
    assert_eq!(catalog::short_in(Lang::De, entry, &catalog::usual(entry)), "2991-10-15 23:55");
    for preset in Board::default().presets {
        assert!(preset.tiles.iter().all(|tile| tile.entry().is_none_or(|e| e.key != "universumszeit")), "{preset:?}");
    }
}

/// The shard stands as the first line of the overlay writes it, on every tile and key; the reading itself keeps the
/// whole name, which the hint shows.
#[test]
fn the_shard_is_shown_short_and_kept_whole() {
    let entry = catalog::entry("shard").unwrap();
    let whole = Reading::Text("ptu_use1b_13459838_010".into());
    for lang in [Lang::De, Lang::En] {
        assert_eq!(shown_in(lang, entry, &whole), "PTU use1b · 010");
        assert_eq!(catalog::short_in(lang, entry, &whole), "PTU use1b · 010");
    }
    assert_eq!(shown_in(Lang::De, entry, &Reading::Text("pub_euw1b_12881860_420".into())), "euw1b · 420");
    assert_eq!(catalog::whole_text(entry, &whole).as_deref(), Some("ptu_use1b_13459838_010"));
    // A name of the game without parts stays as it is and needs no hint.
    let name = Reading::Text("Name".into());
    assert_eq!(shown_in(Lang::De, entry, &name), "Name");
    assert_eq!(catalog::whole_text(entry, &name), None);
    // Another value of text is not cut.
    let place = catalog::entry("ort").unwrap();
    let text = Reading::Text("pub_euw1b_1_2".into());
    assert_eq!(shown_in(Lang::De, place, &text), "pub_euw1b_1_2");
    assert_eq!(catalog::whole_text(place, &text), None);
}

#[test]
fn the_port_is_a_number_the_game_accepts() {
    for (value, wanted) in [("2942", Some(2942)), (" 4000 ", Some(4000)), ("1024", Some(1024)), ("65535", Some(65535))]
    {
        assert_eq!(port_in(Some(value)), wanted, "{value}");
    }
    for value in ["1023", "0", "65536", "-1", "abc", ""] {
        assert_eq!(port_in(Some(value)), None, "{value}");
    }
    assert_eq!(port_in(None), None);
}

#[test]
fn the_reader_connects_to_the_port_of_the_offer_and_waits_at_least_a_second_between_tries() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    // The address of the reader is another port; the offer moves it, on this computer only.
    let key = move || Offer { port: Some(port), ..Offer::default() };
    let reader = Reader::spawn(ADDRESS, Box::new(key), || true, || {}, None);
    let until = Instant::now() + Duration::from_secs(2);
    let mut came = false;
    while Instant::now() < until && !came {
        came = listener.accept().is_ok();
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(reader);
    assert!(came, "the offer's port was used");
    // The game locks out a wrong passphrase for one second.
    assert!(RETRY >= Duration::from_secs(1));
}

/// Buttons stand among the values in the order of the player, keep their size and come back after a restart; a
/// list saved before there were buttons is read and saved letter by letter as it was.
#[test]
fn buttons_are_kept_among_the_values_and_an_earlier_list_stays_as_it_was() {
    let mut board = Board::shipped();
    let own = board.add_own("Cockpit").expect("room");
    let preset = &mut board.presets[own];
    assert!(preset.show("tempo") && preset.show("@v_lights") && preset.show("schilde"));
    assert!(!preset.show("@v_lights"), "each once");
    assert!(!preset.show("@v_eject") && !preset.show("v_lights"), "only what the list of controls holds");
    preset.tiles[1].cells = (3, 1);
    preset.move_tile(1, 0);
    let again = Board::of_value(Some(&board.to_value()));
    assert_eq!(again, board);
    let keys: Vec<&str> = again.presets[own].tiles.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(keys, ["@v_lights", "tempo", "schilde"]);
    let tile = &again.presets[own].tiles[0];
    assert!(tile.control().is_some() && tile.entry().is_none() && tile.cells == (3, 1));
    assert!(again.presets[own].tiles[1].control().is_none(), "a value never acts");

    let text = r#"[{"art":"eigen","name":"Alt","werte":["tempo:gross","fahrwerk","licht:3x2"],"overlay":false}]"#;
    let saved = crate::jsonio::loads(text).expect("json");
    let Value::Array(items) = Board::of_value(Some(&saved)).to_value() else { panic!("a list") };
    let Value::Array(before) = saved else { panic!("a list") };
    assert_eq!(items[0], before[0]);
}

/// The button for a value is offered, never put there by itself, and takes its place and size.
#[test]
fn a_button_takes_the_place_of_its_value_only_when_asked() {
    let mut preset = Preset::shipped(Kind::Ground);
    let (at, cells) = (preset.tiles.iter().position(|t| t.key == "licht").expect("licht"), (2, 1));
    preset.tiles[at].cells = cells;
    let (value, control) = preset.replaceable().into_iter().find(|(value, _)| *value == "licht").expect("offered");
    assert!(preset.replace(value, control));
    assert_eq!((preset.tiles[at].key.as_str(), preset.tiles[at].cells), ("@v_lights", cells));
    assert!(!preset.contains("licht") && !preset.replaceable().iter().any(|(value, _)| *value == "licht"));
    assert!(!preset.replace(value, control));
}

/// Each control names a value of the catalogue, none is told without telemetry, and none stays on once the last
/// message is too old.
#[test]
fn a_control_tells_its_state_only_while_the_telemetry_is_fresh() {
    use super::controls;
    let now = Instant::now();
    let mut state = State::default();
    for control in controls::all() {
        assert!(control.value().is_none_or(|key| super::catalog::entry(key).is_some()), "{}", control.action);
        assert_eq!(control.status(&state, now), None, "{}", control.action);
        assert_eq!(controls::of_key(&control.key()).map(|c| c.action), Some(control.action));
    }
    for message in super::sample::flying() {
        state.take(&message, now);
    }
    let told: Vec<_> = controls::all().filter(|c| c.status(&state, now).is_some()).collect();
    assert!(told.iter().any(|c| c.action == "v_toggle_landing_system"), "{told:?}");
    let later = now + super::FRESH + std::time::Duration::from_millis(1);
    assert!(controls::all().all(|c| c.status(&state, later).is_none()), "old values are no state");
    assert!(controls::of_key("@v_atc_request").expect("atc").status(&state, now).is_none(), "the game does not tell");
}

/// A group with labels, a pin, hidden and copied tiles comes back after a restart as it was; a tile with nothing of its
/// own stays one word.
#[test]
fn groups_and_labels_come_back_after_a_restart() {
    let mut board = Board::shipped();
    let own = board.add_own("Cockpit").expect("room");
    let preset = &mut board.presets[own];
    for key in ["tempo", "@v_lights", "schilde", "wasserstoff"] {
        assert!(preset.show(key));
    }
    let group = preset.put_in_group("@v_lights", None).expect("a new group");
    assert_eq!(preset.tiles[1].id(), group, "in the place of its first tile");
    assert_eq!(preset.put_in_group("tempo", Some(&group)).as_deref(), Some(group.as_str()));
    assert_eq!(preset.put_in_group(&group, None), None, "no group in a group");
    assert!(preset.contains("tempo") && preset.tiles.len() == 3, "it counts as on the preset: {:?}", preset.tiles);
    let copy = preset.duplicate("tempo").expect("a copy");
    assert_eq!(copy, "tempo#2");
    preset.tile_mut("tempo#2").expect("the copy").label = "  Скорость у земли ".into();
    let frame = preset.tile_mut(&group).expect("the group");
    (frame.label, frame.pinned, frame.folded) = ("Посадка".into(), true, true);
    preset.tile_mut("schilde").expect("schilde").hidden = true;
    preset.tile_mut("wasserstoff").expect("wasserstoff").unlabelled = true;

    let saved = board.to_value();
    let again = Board::of_value(Some(&crate::jsonio::loads(&crate::jsonio::dumps(&saved, None, false)).expect("json")));
    let preset = &again.presets[own];
    assert_eq!(again.to_value(), saved);
    let ids: Vec<String> = preset.all_tiles().map(board::Tile::id).collect();
    assert_eq!(ids, [group.as_str(), "@v_lights", "tempo", "tempo#2", "schilde", "wasserstoff"]);
    let frame = preset.tile(&group).expect("the group");
    assert!(frame.pinned && frame.folded && frame.title() == "Посадка");
    assert_eq!(preset.tile("tempo#2").expect("the copy").title(), "Скорость у земли");
    assert_eq!(preset.tile("wasserstoff").expect("wasserstoff").own_label(), Some(""));
    let shown: Vec<String> = preset.shown_tiles().map(board::Tile::id).collect();
    assert_eq!(shown, ["@v_lights", "tempo", "tempo#2", "wasserstoff"], "neither the frame nor what is hidden");
    let Value::Array(items) = saved else { panic!("a list") };
    let Some(Value::Array(werte)) = items[own].get("werte") else { panic!("werte") };
    assert_eq!(
        werte[0].get("inhalt"),
        Some(&Value::Array(vec![
            Value::str("@v_lights"),
            Value::str("tempo"),
            Value::Object(vec![
                ("wert".into(), Value::str("tempo#2")),
                ("titel".into(), Value::str("Скорость у земли"))
            ]),
        ]))
    );
}

/// A copied group holds copies of all its tiles, an apart one leaves them in its place, and nothing is lost or doubled.
#[test]
fn a_group_is_copied_moved_and_taken_apart_whole() {
    let mut preset = Preset { kind: Kind::Own, name: String::new(), tiles: Vec::new(), overlay: true };
    for key in ["tempo", "@v_lights", "schilde"] {
        assert!(preset.show(key));
    }
    let group = preset.put_in_group("tempo", None).expect("a group");
    assert!(preset.put_in_group("@v_lights", Some(&group)).is_some());
    let copy = preset.duplicate(&group).expect("a copy");
    let ids = |preset: &Preset| preset.all_tiles().map(board::Tile::id).collect::<Vec<_>>();
    assert_eq!(ids(&preset), [&group, "tempo", "@v_lights", &copy, "tempo#2", "@v_lights#2", "schilde"]);
    preset.move_tile(1, 0);
    assert_eq!(preset.tiles[0].id(), copy);
    assert!(preset.take_out("tempo#2") && !preset.take_out("tempo#2"));
    assert_eq!(preset.tiles[1].id(), "tempo#2", "right after its group");
    assert!(preset.ungroup(&copy) && !preset.ungroup("schilde"));
    assert_eq!(ids(&preset), ["@v_lights#2", "tempo#2", &group, "tempo", "@v_lights", "schilde"]);
    assert!(preset.hide(&group));
    assert_eq!(ids(&preset), ["@v_lights#2", "tempo#2", "schilde"]);
}

/// A damaged or strange list loses only what is not known: no group in a group, no tile twice, no endless label.
#[test]
fn a_strange_list_of_tiles_is_read_without_harm() {
    let label = "Ж".repeat(500);
    let text = format!(
        r#"[{{"art":"eigen","name":"X","werte":["tempo","tempo","tempo#1","tempo#0","tempo#x","+gruppe",7,null,
        {{"titel":"ohne wert"}},{{"wert":"unbekannt"}},{{"wert":"schilde:9x9","titel":"{label}","fest":"ja"}},
        {{"wert":"+gruppe:3x2","inhalt":["tempo","licht",{{"wert":"+gruppe#2","inhalt":["durst"]}}]}}]}}]"#
    );
    let board = Board::of_value(Some(&crate::jsonio::loads(&text).expect("json")));
    let preset = &board.presets[0];
    let ids: Vec<String> = preset.all_tiles().map(board::Tile::id).collect();
    assert_eq!(ids, ["tempo", "schilde", "+gruppe", "licht"]);
    let shields = preset.tile("schilde").expect("schilde");
    assert_eq!((shields.label.chars().count(), shields.cells, shields.pinned), (board::LABEL_MOST, (1, 1), false));
}

/// The number of the window of a group is its own: kept after a restart, not taken along by a copy, never shared.
#[test]
fn no_two_groups_share_a_window() {
    let mut board = Board::shipped();
    let own = board.add_own("Cockpit").expect("room");
    assert_eq!(board.free_window(), 1);
    let group = board.presets[own].add_group().expect("room");
    board.presets[own].tile_mut(&group).expect("the group").window = 1;
    let copy = board.presets[own].duplicate(&group).expect("a copy");
    assert_eq!((board.presets[own].tile(&copy).expect("the copy").window, board.free_window()), (0, 2));
    let mut again = Board::of_value(Some(&board.to_value()));
    assert_eq!(again, board);
    again.presets[own].tile_mut(&copy).expect("the copy").window = 1;
    let read = Board::of_value(Some(&again.to_value()));
    let windows: Vec<u16> = read.presets[own].tiles.iter().map(|tile| tile.window).collect();
    assert_eq!(windows, [1, 0]);
}

/// How a button is pressed goes with the preset; a click needs no word of its own, a word of a later version keeps the
/// button guarded, and a value has no guard.
#[test]
fn the_guard_of_a_button_is_saved_with_the_preset() {
    use super::controls::Guard;
    let mut board = Board::shipped();
    let own = board.add_own("Pult").expect("room");
    let preset = &mut board.presets[own];
    for key in ["@v_power_toggle", "@v_lights", "@v_toggle_landing_system", "tempo"] {
        assert!(preset.show(key));
    }
    let guard = |board: &Board, key: &str| board.presets[own].tile(key).expect("a tile").guard;
    assert_eq!(guard(&board, "@v_power_toggle"), Guard::Hold, "a slip would end the flight");
    assert_eq!(guard(&board, "@v_lights"), Guard::Click);
    board.presets[own].tile_mut("@v_power_toggle").expect("power").guard = Guard::Click;
    board.presets[own].tile_mut("@v_toggle_landing_system").expect("gear").guard = Guard::Cover;
    let again = Board::of_value(Some(&board.to_value()));
    assert_eq!(again, board, "the choice of the player stays, a click too");
    assert_eq!(Guard::of("spaeter"), Guard::Cover);
    assert!(Guard::ALL.into_iter().all(|guard| Guard::of(guard.saved()) == guard));
}

/// Several tiles are made alike and put side by side, in their order, whatever stood before them; a pinned one stays.
#[test]
fn picked_tiles_are_made_alike_and_stand_side_by_side() {
    use super::board::{Alike, Kind, Preset};
    let mut preset = Preset::shipped(Kind::Own);
    for key in ["schilde", "tempo", "ort", "@v_lights", "quantum"] {
        assert!(preset.show(key));
    }
    preset.tile_mut("ort").expect("a tile").cells = (3, 2);
    preset.tile_mut("quantum").expect("a tile").pinned = true;
    let ids = ["ort", "schilde", "@v_lights", "quantum"].map(String::from);
    preset.make_alike(&ids, Alike::Width);
    let cells = |preset: &Preset, id: &str| preset.tile(id).expect("a tile").cells;
    assert_eq!((cells(&preset, "schilde"), cells(&preset, "@v_lights")), ((3, 1), (3, 1)));
    assert_eq!((cells(&preset, "quantum"), cells(&preset, "tempo")), ((1, 1), (1, 1)));
    preset.make_alike(&ids, Alike::Height);
    assert_eq!(cells(&preset, "schilde"), (3, 2));
    preset.make_alike(&ids, Alike::Together);
    let order: Vec<String> = preset.tiles.iter().map(super::board::Tile::id).collect();
    assert_eq!(order, ["tempo", "ort", "schilde", "@v_lights", "quantum"]);
}

/// A group goes to another preset with all it holds and gets names of its own there; a copy has no window yet.
#[test]
fn tiles_go_to_another_preset_moved_or_copied() {
    use super::board::{Board, Kind, place_kept};
    let mut board = Board::shipped();
    let (from, to) = (1, board.add_own("Пульт").expect("room"));
    let group = board.presets[from].put_in_group("tempo", None).expect("a group");
    board.presets[from].tile_mut(&group).expect("a group").window = 7;
    assert!(board.presets[to].show("tempo"));
    let before = board.clone();
    let ids = [group.clone()];
    let copied = board.send(from, &ids, to, true);
    assert_eq!(board.presets[from], before.presets[from]);
    let copy = board.presets[to].tile(&copied[0]).expect("the copy").clone();
    assert_eq!((copy.window, copy.inside[0].id()), (0, "tempo#2".to_string()));
    let mut board = before.clone();
    let moved = board.send(from, &ids, to, false);
    assert!(board.presets[from].tile(&group).is_none());
    assert_eq!(board.presets[to].tile(&moved[0]).expect("the group").window, 7);
    assert!(board.send(from, &ids, from, true).is_empty() && board.send(from, &ids, 99, true).is_empty());

    // A step back takes over other presets: a shipped one gone with it does not come back by itself.
    let ground = before.presets.iter().position(|preset| preset.kind == Kind::Ground).expect("shipped");
    let mut fewer = before.presets.clone();
    fewer.remove(ground);
    assert_eq!(place_kept(&before.presets, &fewer, to), to - 1);
    let mut board = before.clone();
    board.replace(fewer);
    let read = Board::of_value(Some(&board.to_value()));
    assert!(!read.presets.iter().any(|preset| preset.kind == Kind::Ground));
    board.replace(before.presets.clone());
    assert_eq!(Board::of_value(Some(&board.to_value())).presets, before.presets);
}

/// The look of a tile changes nothing else about it, is saved with it, and is only one the tile can have.
#[test]
fn the_look_of_a_tile_leaves_its_place_size_and_label() {
    use super::board::{Board, Form, Kind, Tile};
    let mut board = Board::shipped();
    let at = board.presets.iter().position(|preset| preset.kind == Kind::Flight).expect("shipped");
    assert!(board.presets[at].show("@v_lights"));
    let tile = board.presets[at].tile_mut("schilde").expect("a tile");
    (tile.cells, tile.label) = ((3, 2), "Щит".into());
    let before = board.presets[at].clone();
    let forms = |key: &str| Tile::new(key).forms();
    assert_eq!(forms("schilde"), [Form::Usual, Form::Number, Form::Bar, Form::Ring]);
    assert_eq!(forms("@v_lights"), [Form::Usual, Form::Switch]);
    assert_eq!(
        (forms("ort"), forms("kompass"), forms("+gruppe")),
        (&[Form::Usual][..], &[Form::Usual][..], &[Form::Usual][..])
    );
    for (id, form) in
        [("schilde", Form::Number), ("schilde", Form::Bar), ("schilde", Form::Ring), ("@v_lights", Form::Switch)]
    {
        board.presets[at].tile_mut(id).expect("a tile").form = form;
        let read = Board::of_value(Some(&board.to_value()));
        assert_eq!(read.presets, board.presets);
        let mut plain = read.presets[at].clone();
        plain.tile_mut(id).expect("a tile").form = Form::Usual;
        board.presets[at].tile_mut(id).expect("a tile").form = Form::Usual;
        assert_eq!(plain, before);
    }
    // One of a later version, or of another tile, is the usual one.
    for (id, form) in [("ort", Form::Ring), ("schilde", Form::Switch)] {
        let mut odd = board.clone();
        assert!(odd.presets[at].show(id) || odd.presets[at].contains(id));
        odd.presets[at].tile_mut(id).expect("a tile").form = form;
        let read = Board::of_value(Some(&odd.to_value()));
        assert_eq!(read.presets[at].tile(id).expect("a tile").form, Form::Usual);
    }
    assert_eq!(Form::of("spaeter"), Form::Usual);
}

/// A preset takes four screens, in no group; each keeps its page, its place in the list and its window.
#[test]
fn a_screen_keeps_its_page_and_a_tab_takes_four() {
    use super::board::{Board, Kind, SCREEN, SCREENS_MOST, turn};
    use super::screen::Page;
    let mut board = Board::shipped();
    let at = board.add_own("Пульт").expect("room");
    let preset = &mut board.presets[at];
    let ids: Vec<String> = (0..SCREENS_MOST).filter_map(|_| preset.add_screen()).collect();
    assert_eq!(ids, ["+schirm", "+schirm#2", "+schirm#3", "+schirm#4"]);
    assert_eq!(preset.tiles.iter().map(|tile| tile.page).collect::<Vec<_>>(), Page::ALL);
    assert_eq!(
        (preset.add_screen(), preset.duplicate(&ids[0]), preset.put_in_group(&ids[0], None)),
        (None, None, None)
    );
    assert!(preset.show("tempo"));
    let group = preset.put_in_group("tempo", None).expect("a group");
    assert_eq!(preset.put_in_group(&ids[1], Some(&group)), None);
    // What a page shows is not on the preset: the same value can still be added, and no button on it is offered twice.
    assert!(!preset.contains("schilde") && preset.shown_tiles().any(|tile| tile.key == "schilde"));
    preset.tile_mut(&ids[2]).expect("a screen").window = 3;
    assert!(turn(&mut board.presets, at, &ids[2], Page::Weapons));
    assert!(
        !turn(&mut board.presets, at, &group, Page::Weapons) && !turn(&mut board.presets, 99, &ids[0], Page::Power)
    );
    let read = Board::of_value(Some(&board.to_value()));
    assert_eq!(read, board);
    assert_eq!(read.pages(), board.pages());

    // A fifth one in a file is left out, one in a group too.
    let text = format!(
        r#"[{{"art":"eigen","name":"x","werte":[{{"wert":"+gruppe","inhalt":[{{"wert":"{SCREEN}"}},"ort"]}},{}]}}]"#,
        (1..=6).map(|n| format!(r#"{{"wert":"{SCREEN}#{}","seite":"spaeter"}}"#, n + 1)).collect::<Vec<_>>().join(",")
    );
    let read = Board::of_value(Some(&crate::jsonio::loads(&text).expect("json")));
    let own = read.presets.iter().find(|preset| preset.kind == Kind::Own).expect("the own one");
    assert_eq!(own.tiles.iter().filter(|tile| tile.is_screen()).count(), SCREENS_MOST);
    assert!(own.tiles[0].inside.len() == 1 && own.tiles[1].page == Page::State);
}

/// The cockpit comes once to a player who has presets already, at their end, and changes none of them.
#[test]
fn the_cockpit_is_added_and_the_other_tabs_stay() {
    use super::board::{Board, Kind};
    let mut old = Board::shipped();
    old.presets.retain(|preset| preset.kind != Kind::Cockpit);
    old.presets[1].name = "Мой полёт".into();
    old.presets[1].tiles.remove(2);
    let read = Board::of_value(Some(&old.to_value()));
    assert_eq!(read.presets[..old.presets.len()], old.presets);
    let cockpit = read.presets.last().expect("the new one");
    assert_eq!((read.presets.len(), cockpit.kind, cockpit.tiles.len()), (old.presets.len() + 1, Kind::Cockpit, 4));
    let mut gone = read.clone();
    assert!(gone.remove(gone.presets.len() - 1));
    assert_eq!(Board::of_value(Some(&gone.to_value())).presets, old.presets);
}
