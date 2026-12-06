//! The menu bar item: the meeting under way and how long it has left, or the next one and when it
//! starts, with a menu of what's coming up. The webview sends the events whenever they change; this
//! side keeps the times current, so the item stays right while the window is hidden.

use chrono::{Datelike, Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IconMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_opener::OpenerExt;

/// The event the webview listens for when a menu item needs it (open, mark done, still going).
pub const TRAY_ACTION: &str = "schedee://tray";
const ID: &str = "schedee";
const MIN: i64 = 60_000;
/// A meeting marked "still going" stays current this long past its scheduled end.
const OVERRUN: i64 = 3 * 60 * MIN;
/// After its scheduled end, a meeting stays in the menu this long, so it can be marked still going.
const GRACE: i64 = 15 * MIN;
/// The next meeting shows in the menu bar from this long before it starts.
const PREVIEW: i64 = 12 * 60 * MIN;
const MAX_ROWS: usize = 12;

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TrayEvent {
  pub id: String,
  pub title: String,
  /// Epoch milliseconds.
  pub start: i64,
  pub end: i64,
  /// "#rrggbb".
  pub color: String,
  pub join: Option<String>,
  pub join_label: Option<String>,
  #[serde(default)]
  pub going: bool,
  /// Minutes before start to remind.
  #[serde(default)]
  pub reminders: Vec<i64>,
  /// Has someone else on it, so it gets the join panel.
  #[serde(default)]
  pub meeting: bool,
}

#[derive(Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrayState {
  pub on: bool,
  pub show_title: bool,
  pub show_time: bool,
  /// Sorted by start.
  pub events: Vec<TrayEvent>,
  /// Send a notification at each event's reminder times.
  #[serde(default)]
  pub reminders: bool,
  /// Minutes before a meeting to offer to join it, or None for never.
  #[serde(default)]
  pub meeting_lead: Option<i64>,
}

#[derive(Default)]
pub struct Tray(Mutex<Inner>);

#[derive(Default)]
struct Inner {
  state: TrayState,
  /// What's on screen, so unchanged ticks leave the menu alone.
  shown: Option<View>,
}

#[derive(Serialize, Clone)]
struct Action<'a> {
  action: &'a str,
  id: &'a str,
}

/// One menu row.
#[derive(Clone, PartialEq, Debug)]
pub enum Row {
  Header(String),
  Event { id: String, label: String, color: String },
  Join { id: String, label: String },
  Done { id: String },
  Going { id: String, on: bool },
  Separator,
}

#[derive(Clone, PartialEq, Debug)]
pub struct View {
  /// Text next to the item; None shows the icon alone.
  pub title: Option<String>,
  /// The colour bar of the meeting shown, or None for the plain icon.
  pub color: Option<String>,
  /// Today's date, for the idle icon.
  pub day: u32,
  pub rows: Vec<Row>,
}

/// "7m", "1h", "1h 5m".
fn span(ms: i64) -> String {
  let m = (ms + MIN - 1).max(0) / MIN;
  match (m / 60, m % 60) {
    (0, m) => format!("{m}m"),
    (h, 0) => format!("{h}h"),
    (h, m) => format!("{h}h {m}m"),
  }
}

/// "5 min", "1 hr", "1 hr 5 min".
pub(crate) fn span_long(ms: i64) -> String {
  let m = (ms + MIN - 1).max(0) / MIN;
  match (m / 60, m % 60) {
    (0, m) => format!("{m} min"),
    (h, 0) => format!("{h} hr"),
    (h, m) => format!("{h} hr {m} min"),
  }
}

fn clip(s: &str, n: usize) -> String {
  let s = if s.trim().is_empty() { "(No title)" } else { s.trim() };
  if s.chars().count() <= n {
    s.to_string()
  } else {
    format!("{}…", s.chars().take(n - 1).collect::<String>().trim_end())
  }
}

pub(crate) fn clock(ms: i64) -> String {
  Local
    .timestamp_millis_opt(ms)
    .single()
    .map(|t| t.format("%-I:%M %p").to_string())
    .unwrap_or_default()
}

fn day_label(ms: i64, now: i64) -> String {
  let (Some(d), Some(n)) = (
    Local.timestamp_millis_opt(ms).single(),
    Local.timestamp_millis_opt(now).single(),
  ) else {
    return String::new();
  };
  match (d.date_naive() - n.date_naive()).num_days() {
    0 => "Today".into(),
    1 => "Tomorrow".into(),
    _ => d.format("%A").to_string(),
  }
}

/// The meeting under way. One the user said is still going wins over one that started since,
/// since they're still in it; otherwise the latest to start.
fn current(events: &[TrayEvent], now: i64) -> Option<&TrayEvent> {
  events
    .iter()
    .filter(|e| e.start <= now && (now < e.end || (e.going && now < e.end + OVERRUN)))
    .max_by_key(|e| (e.going, e.start))
}

/// The meeting that most recently reached its scheduled end, for a short while after.
fn just_ended(events: &[TrayEvent], now: i64) -> Option<&TrayEvent> {
  events
    .iter()
    .filter(|e| !e.going && e.start < e.end && e.end <= now && now < e.end + GRACE)
    .max_by_key(|e| e.end)
}

pub fn view(s: &TrayState, now: i64) -> View {
  let cur = current(&s.events, now);
  let next = s.events.iter().find(|e| e.start > now);
  let (shown, time) = match (cur, next) {
    (Some(c), _) if now < c.end => (Some(c), format!("{} left", span(c.end - now))),
    (Some(c), _) => (Some(c), format!("{} over", span(now - c.end))),
    (None, Some(n)) if n.start - now <= PREVIEW => (Some(n), format!("in {}", span(n.start - now))),
    _ => (None, String::new()),
  };
  let title = shown.and_then(|e| match (s.show_title, s.show_time) {
    (true, true) => Some(format!("{} · {time}", clip(&e.title, 28))),
    (true, false) => Some(clip(&e.title, 28)),
    (false, true) => Some(time.clone()),
    (false, false) => None,
  });

  let mut rows = Vec::new();
  let event_row = |e: &TrayEvent| Row::Event {
    id: e.id.clone(),
    label: format!("{} · {}", clock(e.start), clip(&e.title, 40)),
    color: e.color.clone(),
  };
  let join_row = |e: &TrayEvent| {
    e.join.as_ref().map(|_| Row::Join {
      id: e.id.clone(),
      label: format!("Join {}", e.join_label.as_deref().unwrap_or("call")),
    })
  };
  if let Some(e) = just_ended(&s.events, now) {
    rows.push(Row::Header(format!("Ended {} ago", span_long(now - e.end))));
    rows.push(event_row(e));
    rows.push(Row::Done { id: e.id.clone() });
    rows.push(Row::Going { id: e.id.clone(), on: false });
  }
  if let Some(c) = cur {
    if !rows.is_empty() {
      rows.push(Row::Separator);
    }
    rows.push(Row::Header(if now < c.end {
      format!("Ending in {}", span_long(c.end - now))
    } else {
      format!("Over by {}", span_long(now - c.end))
    }));
    rows.push(event_row(c));
    rows.extend(join_row(c));
    rows.push(Row::Done { id: c.id.clone() });
    rows.push(Row::Going { id: c.id.clone(), on: c.going });
  }
  let mut day = String::new();
  for (count, e) in s.events.iter().filter(|e| e.start > now).take(MAX_ROWS).enumerate() {
    let label = day_label(e.start, now);
    if label != day {
      if !rows.is_empty() {
        rows.push(Row::Separator);
      }
      rows.push(Row::Header(label.clone()));
      day = label;
    }
    rows.push(event_row(e));
    if count == 0 {
      rows.extend(join_row(e));
    }
  }
  if rows.is_empty() {
    rows.push(Row::Header("Nothing else today or tomorrow".into()));
  }
  View {
    title,
    color: shown.map(|e| e.color.clone()),
    day: Local.timestamp_millis_opt(now).single().map_or(1, |d| d.day()),
    rows,
  }
}

fn hex(c: &str) -> [u8; 3] {
  let c = c.trim_start_matches('#');
  let p = |i: usize| u8::from_str_radix(c.get(i..i + 2).unwrap_or("88"), 16).unwrap_or(0x88);
  [p(0), p(2), p(4)]
}

/// A rounded vertical bar in the calendar's colour, `w` by `h` pixels.
fn bar(color: &str, w: u32, h: u32, inset: u32) -> Image<'static> {
  let [r, g, b] = hex(color);
  let mut px = vec![0u8; (w * h * 4) as usize];
  for y in inset..h - inset {
    for x in 0..w {
      let cap = y == inset || y == h - inset - 1;
      if cap && (x == 0 || x == w - 1) {
        continue;
      }
      let i = ((y * w + x) * 4) as usize;
      px[i..i + 4].copy_from_slice(&[r, g, b, 255]);
    }
  }
  Image::new_owned(px, w, h)
}

/// The idle icon: a calendar page with today's date, as a template so macOS tints it.
fn calendar(day: u32) -> Image<'static> {
  Image::new_owned(crate::icon::calendar(day), crate::icon::SIZE, crate::icon::SIZE)
}

fn menu<R: Runtime>(app: &AppHandle<R>, rows: &[Row]) -> tauri::Result<Menu<R>> {
  let m = Menu::new(app)?;
  for r in rows {
    match r {
      Row::Header(t) => m.append(&MenuItem::new(app, t, false, None::<&str>)?)?,
      Row::Event { id, label, color } => m.append(&IconMenuItem::with_id(
        app,
        format!("open:{id}"),
        label,
        true,
        Some(bar(color, 3, 14, 0)),
        None::<&str>,
      )?)?,
      Row::Join { id, label } => {
        m.append(&MenuItem::with_id(app, format!("join:{id}"), label, true, None::<&str>)?)?
      }
      Row::Done { id } => m.append(&MenuItem::with_id(
        app,
        format!("done:{id}"),
        "Mark as done",
        true,
        None::<&str>,
      )?)?,
      Row::Going { id, on } => m.append(&CheckMenuItem::with_id(
        app,
        format!("going:{id}"),
        "Still going",
        true,
        *on,
        None::<&str>,
      )?)?,
      Row::Separator => m.append(&PredefinedMenuItem::separator(app)?)?,
    }
  }
  m.append(&PredefinedMenuItem::separator(app)?)?;
  m.append(&MenuItem::with_id(app, "app", "Open Schedee", true, None::<&str>)?)?;
  m.append(&MenuItem::with_id(app, "quit", "Quit Schedee", true, None::<&str>)?)?;
  Ok(m)
}

/// The call link of an event the menu bar knows about.
pub(crate) fn join_url<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<String> {
  let tray = app.state::<Tray>();
  let inner = tray.0.lock().ok()?;
  inner.state.events.iter().find(|e| e.id == id).and_then(|e| e.join.clone())
}

fn on_menu<R: Runtime>(app: &AppHandle<R>, id: &str) {
  match id.split_once(':') {
    Some(("join", ev)) => {
      if let Some(url) = join_url(app, ev) {
        let _ = app.opener().open_url(url, None::<&str>);
      }
    }
    Some((action @ ("open" | "done" | "going"), ev)) => {
      if action == "open" {
        crate::desktop::reveal(app);
      }
      let _ = app.emit(TRAY_ACTION, Action { action, id: ev });
    }
    _ if id == "app" => crate::desktop::reveal(app),
    _ if id == "quit" => app.exit(0),
    _ => {}
  }
}

fn icon<R: Runtime>(app: &AppHandle<R>) -> Option<TrayIcon<R>> {
  app.tray_by_id(ID)
}

/// Brings the item up to date with the time and the latest state.
fn render<R: Runtime>(app: &AppHandle<R>) {
  let state = app.state::<Tray>();
  let Ok(mut inner) = state.0.lock() else {
    return;
  };
  if !inner.state.on {
    if let Some(t) = icon(app) {
      let _ = t.set_visible(false);
    }
    inner.shown = None;
    return;
  }
  let now = Local::now().timestamp_millis();
  let v = view(&inner.state, now);
  if inner.shown.as_ref() == Some(&v) {
    return;
  }
  let tray = match icon(app) {
    Some(t) => t,
    None => match TrayIconBuilder::with_id(ID)
      .show_menu_on_left_click(true)
      .on_menu_event(|app, e| on_menu(app, e.id().as_ref()))
      .build(app)
    {
      Ok(t) => t,
      Err(e) => {
        log::warn!("menu bar item: {e}");
        return;
      }
    },
  };
  let _ = tray.set_visible(true);
  let old = inner.shown.take();
  if old.as_ref().map(|o| (&o.color, o.title.is_some(), o.day))
    != Some((&v.color, v.title.is_some(), v.day))
  {
    match &v.color {
      Some(c) => {
        let _ = tray.set_icon(Some(bar(c, 6, 36, 5)));
        let _ = tray.set_icon_as_template(false);
      }
      None => {
        let _ = tray.set_icon(Some(calendar(v.day)));
        let _ = tray.set_icon_as_template(true);
      }
    }
  }
  if old.as_ref().map(|o| &o.title) != Some(&v.title) {
    let _ = tray.set_title(v.title.as_deref().map(|t| format!(" {t}")));
  }
  if old.as_ref().map(|o| &o.rows) != Some(&v.rows) {
    match menu(app, &v.rows) {
      Ok(m) => {
        let _ = tray.set_menu(Some(m));
      }
      Err(e) => log::warn!("menu bar menu: {e}"),
    }
  }
  inner.shown = Some(v);
}

#[tauri::command]
pub fn tray_set<R: Runtime>(app: AppHandle<R>, tray: State<'_, Tray>, state: TrayState) {
  if let Ok(mut inner) = tray.0.lock() {
    if inner.state == state {
      return;
    }
    inner.state = state;
  }
  let handle = app.clone();
  let _ = app.run_on_main_thread(move || render(&handle));
}

/// Keeps the times current: checks every few seconds and redraws only what changed.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
  let app = app.clone();
  std::thread::spawn(move || loop {
    std::thread::sleep(Duration::from_secs(5));
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
      render(&handle);
      let state = handle.state::<Tray>().0.lock().map(|t| t.state.clone()).ok();
      if let Some(state) = state {
        crate::alerts::check(&handle, &state, Local::now().timestamp_millis());
      }
    });
  });
}

#[cfg(test)]
mod tests {
  use super::*;

  fn ev(id: &str, start: i64, end: i64) -> TrayEvent {
    TrayEvent {
      id: id.into(),
      title: format!("Event {id}"),
      start: start * MIN,
      end: end * MIN,
      color: "#3366cc".into(),
      join: None,
      join_label: None,
      going: false,
      reminders: vec![],
      meeting: false,
    }
  }

  fn state(events: Vec<TrayEvent>) -> TrayState {
    TrayState { on: true, show_title: true, show_time: true, events, ..Default::default() }
  }

  #[test]
  fn shows_the_meeting_under_way_and_its_time_left() {
    let v = view(&state(vec![ev("a", 0, 30), ev("b", 60, 90)]), 23 * MIN);
    assert_eq!(v.title.as_deref(), Some("Event a · 7m left"));
    assert_eq!(v.rows[0], Row::Header("Ending in 7 min".into()));
    assert!(v.rows.contains(&Row::Done { id: "a".into() }));
  }

  #[test]
  fn shows_the_next_meeting_once_one_is_over_or_done() {
    // "a" is gone from the list once it's done; "b" is next.
    let v = view(&state(vec![ev("b", 60, 90)]), 23 * MIN);
    assert_eq!(v.title.as_deref(), Some("Event b · in 37m"));
    let v = view(&state(vec![ev("a", 0, 30), ev("b", 60, 90)]), 31 * MIN);
    assert_eq!(v.title.as_deref(), Some("Event b · in 29m"));
  }

  #[test]
  fn a_meeting_still_going_counts_its_overrun() {
    let mut a = ev("a", 0, 30);
    a.going = true;
    let v = view(&state(vec![a, ev("b", 60, 90)]), 38 * MIN);
    assert_eq!(v.title.as_deref(), Some("Event a · 8m over"));
    assert_eq!(v.rows[0], Row::Header("Over by 8 min".into()));
    assert!(v.rows.contains(&Row::Going { id: "a".into(), on: true }));
  }

  #[test]
  fn a_meeting_that_just_ended_can_still_be_marked_still_going() {
    let s = state(vec![ev("a", 0, 30), ev("b", 60, 90)]);
    let v = view(&s, 33 * MIN);
    // The menu bar moves on to the next meeting...
    assert_eq!(v.title.as_deref(), Some("Event b · in 27m"));
    // ...while the menu keeps the one that just ended, for a while.
    assert_eq!(v.rows[0], Row::Header("Ended 3 min ago".into()));
    assert!(v.rows.contains(&Row::Going { id: "a".into(), on: false }));
    assert!(v.rows.contains(&Row::Done { id: "a".into() }));
    let later = view(&s, 46 * MIN);
    assert!(!later.rows.contains(&Row::Done { id: "a".into() }));
  }

  #[test]
  fn a_meeting_still_going_wins_over_the_one_that_started_since() {
    let mut a = ev("a", 0, 30);
    a.going = true;
    let v = view(&state(vec![a, ev("b", 30, 60)]), 35 * MIN);
    assert_eq!(v.title.as_deref(), Some("Event a · 5m over"));
  }

  #[test]
  fn far_off_meetings_stay_out_of_the_menu_bar_but_in_the_menu() {
    let v = view(&state(vec![ev("b", 13 * 60, 14 * 60)]), 0);
    assert_eq!(v.title, None);
    assert_eq!(v.color, None);
    assert!(v.rows.iter().any(|r| matches!(r, Row::Event { id, .. } if id == "b")));
  }

  #[test]
  fn title_and_time_can_each_be_hidden() {
    let mut s = state(vec![ev("a", 0, 90)]);
    s.show_title = false;
    assert_eq!(view(&s, 0).title.as_deref(), Some("1h 30m left"));
    s.show_title = true;
    s.show_time = false;
    assert_eq!(view(&s, 0).title.as_deref(), Some("Event a"));
  }

  #[test]
  fn offers_to_join_the_current_and_next_meeting() {
    let mut a = ev("a", 0, 30);
    a.join = Some("https://example.com/a".into());
    a.join_label = Some("Zoom".into());
    let mut b = ev("b", 60, 90);
    b.join = Some("https://example.com/b".into());
    let v = view(&state(vec![a, b]), 10 * MIN);
    assert!(v.rows.contains(&Row::Join { id: "a".into(), label: "Join Zoom".into() }));
    assert!(v.rows.contains(&Row::Join { id: "b".into(), label: "Join call".into() }));
  }

  #[test]
  fn long_titles_are_clipped() {
    assert_eq!(clip("A very long meeting title that goes on", 12), "A very long…");
    assert_eq!(clip("  ", 12), "(No title)");
  }
}
