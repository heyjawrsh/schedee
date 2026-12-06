/**
 * Desktop-only conveniences: opening at login, system-wide shortcuts and the menu bar item. Choices are
 * kept on this device and handed to the OS at startup.
 */
import { parseKeys, type TrayEvent } from "@schedee/core";
import type { AlertPrefs, GlobalAction, MenuBarPrefs } from "@schedee/ui";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const KEY = "schedee.shortcuts";
const DEFAULTS: Record<GlobalAction, string> = {
	show: "Ctrl+Option+Cmd+S",
	"new-event": "Ctrl+Option+Cmd+N",
};
const ACTIONS = Object.keys(DEFAULTS) as GlobalAction[];

/** Each shortcut's typed keys, or "" when off. */
export function savedShortcuts(): Record<GlobalAction, string> {
	try {
		const raw = localStorage.getItem(KEY);
		return { ...DEFAULTS, ...(raw ? JSON.parse(raw) : {}) };
	} catch {
		return { ...DEFAULTS };
	}
}

function save(all: Record<GlobalAction, string>) {
	try {
		localStorage.setItem(KEY, JSON.stringify(all));
	} catch {
		// Storage can be unavailable; the keys still work until the app quits.
	}
}

/** "⌃⌥⌘S", or "" when off. */
export const shortcutLabel = (keys: string) => parseKeys(keys)?.label ?? "";

/** Registers one shortcut. Resolves false when the keys can't be read or another app has them. */
async function register(action: GlobalAction, keys: string) {
	const combo = keys ? parseKeys(keys) : null;
	if (keys && !combo) return false;
	try {
		await invoke("shortcut_set", {
			action,
			keys: combo?.accelerator ?? "",
		});
		return true;
	} catch (e) {
		console.warn(`Couldn't set the shortcut to ${action}:`, e);
		return false;
	}
}

/** Registers the saved shortcuts. One that's taken stays saved and is tried again next launch. */
export async function registerShortcuts() {
	const all = savedShortcuts();
	await Promise.all(ACTIONS.map((a) => register(a, all[a])));
}

/** Changes one shortcut and remembers it if the OS takes it. */
export async function setShortcut(action: GlobalAction, keys: string) {
	if (!(await register(action, keys))) return false;
	save({ ...savedShortcuts(), [action]: keys });
	return true;
}

export const launchAtLogin = () =>
	invoke<boolean>("autostart_get").catch(() => false);
export const setLaunchAtLogin = (on: boolean) =>
	invoke("autostart_set", { on });

/** Calls back when the new-event shortcut is pressed; returns a function that stops. */
export function onNewEventShortcut(run: () => void): () => void {
	const off = listen("schedee://new-event", run);
	return () => void off.then((f) => f());
}

const MENU_BAR_KEY = "schedee.menuBar";
const GOING_KEY = "schedee.stillGoing";
const ALERTS_KEY = "schedee.alerts";

function load<T>(key: string, fallback: T): T {
	try {
		const raw = localStorage.getItem(key);
		return raw ? { ...fallback, ...JSON.parse(raw) } : fallback;
	} catch {
		return fallback;
	}
}

function store(key: string, value: unknown) {
	try {
		localStorage.setItem(key, JSON.stringify(value));
	} catch {
		// Storage can be unavailable; the choice still lasts until the app quits.
	}
}

export const menuBarPrefs = () =>
	load<MenuBarPrefs>(MENU_BAR_KEY, { on: true, title: true, time: true });
export const saveMenuBarPrefs = (p: MenuBarPrefs) => store(MENU_BAR_KEY, p);

export const alertPrefs = () =>
	load<AlertPrefs>(ALERTS_KEY, { reminders: true, meetingLead: 5 });
export const saveAlertPrefs = (p: AlertPrefs) => store(ALERTS_KEY, p);

/** Meetings the user said are still going, kept so a restart doesn't drop them. */
export const stillGoing = () =>
	new Set(Object.keys(load<Record<string, true>>(GOING_KEY, {})));
export const saveStillGoing = (ids: ReadonlySet<string>) =>
	store(GOING_KEY, Object.fromEntries([...ids].map((id) => [id, true])));

/** Hands the menu bar, reminders and join panel their events; they keep time by themselves. */
export const setTray = (
	prefs: MenuBarPrefs,
	alerts: AlertPrefs,
	events: TrayEvent[],
) =>
	invoke("tray_set", {
		state: {
			on: prefs.on,
			showTitle: prefs.title,
			showTime: prefs.time,
			events,
			reminders: alerts.reminders,
			meetingLead: alerts.meetingLead,
		},
	}).catch((e: unknown) => console.warn("Couldn't update the menu bar:", e));

export interface TrayAction {
	action: "open" | "done" | "going";
	id: string;
}

/** Calls back when a menu bar item needs the app; returns a function that stops. */
export function onTrayAction(run: (a: TrayAction) => void): () => void {
	const off = listen<TrayAction>("schedee://tray", (e) => run(e.payload));
	return () => void off.then((f) => f());
}
