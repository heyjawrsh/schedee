//! Event reminders as macOS notifications, and a small panel with Join before a meeting with a
//! call link. Both run off the menu bar's events and clock, so they work while the window is hidden.

use crate::tray::{clock, span_long, TrayEvent, TrayState};
use std::collections::HashSet;
use std::sync::Mutex;
use tauri::{AppHandle, LogicalPosition, Manager, Runtime, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

const MIN: i64 = 60_000;
/// A reminder this late (after sleep, say) is skipped rather than shown stale.
const STALE: i64 = 2 * MIN;
/// The join panel stays up this long after a meeting starts, unless dismissed.
const PROMPT_AFTER: i64 = 5 * MIN;
const PROMPT: &str = "prompt";
const PROMPT_SIZE: (f64, f64) = (360.0, 84.0);

#[derive(Default)]
pub struct Alerts(Mutex<Inner>);

#[derive(Default)]
struct Inner {
  /// When reminders were last checked; nothing before it fires.
  last: Option<i64>,
  fired: HashSet<String>,
  dismissed: HashSet<String>,
  /// The meeting the panel is showing.
  prompt: Option<String>,
}

/// Reminders whose time came between `from` (exclusive) and `to`, minus any too late to help.
pub fn reminders_due(events: &[TrayEvent], from: i64, to: i64) -> Vec<(&TrayEvent, i64)> {
  events
    .iter()
    .flat_map(|e| e.reminders.iter().map(move |&m| (e, m)))
    .filter(|&(e, m)| {
      let at = e.start - m * MIN;
      from < at && at <= to && to - at <= STALE
    })
    .collect()
}

/// The meeting to offer to join: one with someone else and a call link, from `lead` minutes before
/// it starts until a few minutes in.
pub fn prompt_due<'a>(
  events: &'a [TrayEvent],
  now: i64,
  lead: Option<i64>,
  dismissed: &HashSet<String>,
) -> Option<&'a TrayEvent> {
  let lead = lead? * MIN;
  events
    .iter()
    .filter(|e| {
      e.meeting
        && e.join.is_some()
        && !dismissed.contains(&e.id)
        && e.start - lead <= now
        && now < (e.start + PROMPT_AFTER).min(e.end)
    })
    .min_by_key(|e| e.start)
}

/// "10:30 AM · in 10 min", or "10:30 AM · now".
pub fn reminder_body(e: &TrayEvent, now: i64) -> String {
  let left = e.start - now;
  if left < MIN / 2 {
    format!("{} · now", clock(e.start))
  } else {
    format!("{} · in {}", clock(e.start), span_long(left))
  }
}

fn open_prompt<R: Runtime>(app: &AppHandle<R>, e: &TrayEvent) {
  if let Some(w) = app.get_webview_window(PROMPT) {
    let _ = w.close();
  }
  let query = url::form_urlencoded::Serializer::new(String::new())
    .append_pair("prompt", &e.id)
    .append_pair("title", &e.title)
    .append_pair("start", &e.start.to_string())
    .append_pair("color", &e.color)
    .append_pair("join", e.join_label.as_deref().unwrap_or("call"))
    .finish();
  let (w, h) = PROMPT_SIZE;
  let x = app
    .primary_monitor()
    .ok()
    .flatten()
    .map(|m| m.size().to_logical::<f64>(m.scale_factor()).width - w - 12.0)
    .unwrap_or(800.0);
  let built = WebviewWindowBuilder::new(app, PROMPT, WebviewUrl::App(format!("index.html?{query}").into()))
    .title("Schedee")
    .inner_size(w, h)
    .position(x, 40.0)
    .decorations(false)
    .resizable(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .focused(false)
    .visible_on_all_workspaces(true)
    .shadow(true)
    .build();
  match built {
    Ok(win) => {
      let _ = win.set_position(LogicalPosition::new(x, 40.0));
    }
    Err(err) => log::warn!("join panel: {err}"),
  }
}

fn close_prompt<R: Runtime>(app: &AppHandle<R>) {
  if let Some(w) = app.get_webview_window(PROMPT) {
    let _ = w.close();
  }
}

/// Sends reminders that came due and opens or closes the join panel.
pub fn check<R: Runtime>(app: &AppHandle<R>, state: &TrayState, now: i64) {
  let alerts = app.state::<Alerts>();
  let Ok(mut inner) = alerts.0.lock() else {
    return;
  };
  let from = inner.last.unwrap_or(now);
  inner.last = Some(now);
  if state.reminders {
    for (e, m) in reminders_due(&state.events, from, now) {
      if !inner.fired.insert(format!("{}|{m}", e.id)) {
        continue;
      }
      let title = if e.title.trim().is_empty() { "(No title)" } else { e.title.trim() };
      let _ = app
        .notification()
        .builder()
        .title(title)
        .body(reminder_body(e, now))
        .show();
    }
  }
  let due = prompt_due(&state.events, now, state.meeting_lead, &inner.dismissed);
  let want = due.map(|e| e.id.clone());
  if want != inner.prompt || (want.is_some() && app.get_webview_window(PROMPT).is_none()) {
    match due {
      Some(e) => open_prompt(app, e),
      None => close_prompt(app),
    }
    inner.prompt = want;
  }
}

/// The panel's buttons: join the call, or just dismiss. Either way it stays closed for that meeting.
#[tauri::command]
pub fn prompt_act<R: Runtime>(
  app: AppHandle<R>,
  alerts: State<'_, Alerts>,
  id: String,
  join: bool,
) {
  if join {
    if let Some(url) = crate::tray::join_url(&app, &id) {
      let _ = app.opener().open_url(url, None::<&str>);
    }
  }
  if let Ok(mut inner) = alerts.0.lock() {
    inner.dismissed.insert(id);
    inner.prompt = None;
  }
  close_prompt(&app);
}

#[cfg(test)]
mod tests {
  use super::*;

  fn ev(id: &str, start: i64, end: i64) -> TrayEvent {
    TrayEvent {
      id: id.into(),
      title: id.into(),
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

  #[test]
  fn reminds_once_at_each_time_and_skips_stale_ones() {
    let mut a = ev("a", 60, 90);
    a.reminders = vec![10, 0];
    let events = vec![a];
    let ids = |from: i64, to: i64| {
      reminders_due(&events, from * MIN, to * MIN)
        .iter()
        .map(|(e, m)| format!("{}|{m}", e.id))
        .collect::<Vec<_>>()
    };
    assert_eq!(ids(49, 50), vec!["a|10"]);
    assert!(ids(50, 51).is_empty());
    assert_eq!(ids(59, 60), vec!["a|0"]);
    // Asleep through it: from before to well after.
    assert!(ids(40, 55).is_empty());
  }

  #[test]
  fn offers_to_join_meetings_with_a_call_from_the_lead_time() {
    let mut m = ev("m", 60, 90);
    m.meeting = true;
    m.join = Some("https://example.com/m".into());
    let mut solo = ev("solo", 60, 90);
    solo.join = Some("https://example.com/s".into());
    let events = vec![solo, m];
    let none = HashSet::new();
    let due = |now: i64, lead: Option<i64>| prompt_due(&events, now * MIN, lead, &none).map(|e| e.id.as_str());
    assert_eq!(due(54, Some(5)), None);
    assert_eq!(due(55, Some(5)), Some("m"));
    assert_eq!(due(64, Some(5)), Some("m"));
    assert_eq!(due(65, Some(5)), None);
    assert_eq!(due(58, None), None);
    let dismissed = HashSet::from(["m".to_string()]);
    assert_eq!(prompt_due(&events, 58 * MIN, Some(5), &dismissed), None);
  }
}
