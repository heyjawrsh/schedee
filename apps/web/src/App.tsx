import {
	type CalendarSnapshot,
	type EditResult,
	Temporal,
	type TrayEvent,
	trayEvents,
} from "@schedee/core";
import {
	type AlertPrefs,
	type CalDavLogin,
	type GlobalAction,
	type MenuBarPrefs,
	Schedee,
	type Theme,
	type ThemeChoice,
} from "@schedee/ui";
import { useEffect, useMemo, useRef, useState } from "react";
import { demoSeed } from "./demo";
import {
	alertPrefs,
	launchAtLogin,
	menuBarPrefs,
	onNewEventShortcut,
	onTrayAction,
	registerShortcuts,
	saveAlertPrefs,
	savedShortcuts,
	saveMenuBarPrefs,
	saveStillGoing,
	setLaunchAtLogin,
	setShortcut,
	setTray,
	shortcutLabel,
	stillGoing,
} from "./desktop";
import {
	addCalDavAccount,
	addGoogleAccount,
	reconnectCalDavAccount,
	reconnectGoogleAccount,
	removeAccount,
	SYNC_EVERY_MS,
	syncAll,
} from "./providers/accounts";
import { ICLOUD_SERVER } from "./providers/caldav/sync";
import { subscribeFeed, unsubscribeFeed } from "./providers/feeds";
import { isDesktop } from "./providers/google/desktop";
import { createLocalStore, type LocalStore } from "./store/db";

declare global {
	interface Window {
		/** Injected by the fidelity harness and tests: render this static snapshot instead of the store. */
		__SCHEDEE_SNAPSHOT__?: CalendarSnapshot | null;
		__SCHEDEE_THEME__?: Theme;
		__SCHEDEE_SCROLL_TOP__?: number;
		__SCHEDEE_SELECT__?: string;
		/** For tests: resolves once every edit so far is saved. */
		__SCHEDEE_SAVED__?: () => Promise<void>;
	}
}

const systemTheme = (): Theme =>
	matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
const zone = Temporal.Now.timeZoneId();
const zoneLabel =
	new Intl.DateTimeFormat("en-US", { timeZoneName: "short" })
		.formatToParts(new Date())
		.find((p) => p.type === "timeZoneName")?.value ?? zone;
const nowIso = () =>
	Temporal.Now.plainDateTimeISO().toString({ smallestUnit: "second" });

const THEME_KEY = "schedee.theme";
const readChoice = (): ThemeChoice => {
	try {
		const v = localStorage.getItem(THEME_KEY);
		return v === "light" || v === "dark" ? v : "system";
	} catch {
		return "system";
	}
};

/** The theme in effect, the saved choice, and a setter that remembers it on this device. */
function useTheme(): [Theme, ThemeChoice, (t: ThemeChoice) => void] {
	const [choice, setChoice] = useState<ThemeChoice>(readChoice);
	const [system, setSystem] = useState<Theme>(systemTheme);
	useEffect(() => {
		const mq = matchMedia("(prefers-color-scheme: dark)");
		const onChange = () => setSystem(systemTheme());
		mq.addEventListener("change", onChange);
		return () => mq.removeEventListener("change", onChange);
	}, []);
	const choose = (t: ThemeChoice) => {
		setChoice(t);
		try {
			if (t === "system") localStorage.removeItem(THEME_KEY);
			else localStorage.setItem(THEME_KEY, t);
		} catch {
			// Storage can be unavailable (private windows); the choice still lasts this session.
		}
	};
	const theme =
		window.__SCHEDEE_THEME__ ?? (choice === "system" ? system : choice);
	return [theme, choice, choose];
}

/** Live data: the local store, plus a clock that ticks every 30 seconds. */
function useLiveSnapshot(
	enabled: boolean,
): [CalendarSnapshot | null, LocalStore | null] {
	const [store, setStore] = useState<LocalStore | null>(null);
	const [data, setData] = useState<Pick<
		CalendarSnapshot,
		"accounts" | "events" | "done"
	> | null>(null);
	const [now, setNow] = useState(nowIso);
	useEffect(() => {
		if (!enabled) return;
		const s = createLocalStore(demoSeed);
		setStore(s);
		window.__SCHEDEE_SAVED__ = () => s.settled();
		const off = s.subscribe(setData);
		const tick = setInterval(() => setNow(nowIso()), 30_000);
		// Synced accounts: pull on start, on a timer, and when the window comes back.
		const pull = () => void s.ready.then(() => syncAll(s));
		pull();
		const timer = setInterval(pull, SYNC_EVERY_MS);
		addEventListener("focus", pull);
		// Edits made offline go out as soon as the network is back.
		addEventListener("online", pull);
		return () => {
			off();
			clearInterval(tick);
			clearInterval(timer);
			removeEventListener("focus", pull);
			removeEventListener("online", pull);
		};
	}, [enabled]);
	const snapshot = useMemo(
		() =>
			data ? { ...data, now, timeZone: zone, timeZoneLabel: zoneLabel } : null,
		[data, now],
	);
	return [snapshot, store];
}

const labels = () => {
	const keys = savedShortcuts();
	return {
		show: shortcutLabel(keys.show),
		"new-event": shortcutLabel(keys["new-event"]),
	};
};

/** Desktop: opening at login, the system-wide shortcuts, and the menu bar item. */
function useDesktop(
	enabled: boolean,
	live: CalendarSnapshot | null,
	store: LocalStore | null,
) {
	const [atLogin, setAtLogin] = useState(false);
	const [shortcuts, setShortcuts] = useState(labels);
	const [createRequest, setCreateRequest] = useState(0);
	const [menuBar, setMenuBar] = useState(menuBarPrefs);
	const [alerts, setAlerts] = useState(alertPrefs);
	const [going, setGoing] = useState(stillGoing);
	const [openRequest, setOpenRequest] = useState<{
		id: string;
		date: string;
		n: number;
	}>();
	useEffect(() => {
		if (!enabled) return;
		void launchAtLogin().then(setAtLogin);
		void registerShortcuts();
		return onNewEventShortcut(() => setCreateRequest((n) => n + 1));
	}, [enabled]);

	// The menu bar item gets the next two days whenever they change; it keeps time by itself.
	const tray = useRef<TrayEvent[]>([]);
	useEffect(() => {
		if (!enabled || !live) return;
		tray.current = trayEvents(live, going);
		void setTray(menuBar, alerts, tray.current);
	}, [enabled, live, going, menuBar, alerts]);

	const latest = useRef({ live, store, going });
	latest.current = { live, store, going };
	useEffect(() => {
		if (!enabled) return;
		const setGoingSaved = (next: Set<string>) => {
			saveStillGoing(next);
			setGoing(next);
		};
		return onTrayAction(({ action, id }) => {
			const e = tray.current.find((t) => t.id === id);
			const { live, store, going } = latest.current;
			if (!e || !live) return;
			if (action === "open") {
				const date = Temporal.Instant.fromEpochMilliseconds(e.start)
					.toZonedDateTimeISO(live.timeZone)
					.toPlainDate()
					.toString();
				setOpenRequest((r) => ({ id, date, n: (r?.n ?? 0) + 1 }));
			} else if (action === "done") {
				void store?.setDone(id, e.calendarId, nowIso());
				if (going.has(id))
					setGoingSaved(new Set([...going].filter((g) => g !== id)));
			} else {
				const next = new Set(going);
				if (!next.delete(id)) next.add(id);
				setGoingSaved(next);
			}
		});
	}, [enabled]);

	if (!enabled) return {};
	return {
		launchAtLogin: atLogin,
		onLaunchAtLogin: (on: boolean) =>
			void setLaunchAtLogin(on)
				.then(() => setAtLogin(on))
				.catch((e: unknown) =>
					console.warn("Couldn't change opening at login:", e),
				),
		globalShortcuts: shortcuts,
		onGlobalShortcut: async (action: GlobalAction, keys: string) => {
			const ok = await setShortcut(action, keys);
			if (ok) setShortcuts(labels());
			return ok;
		},
		createRequest,
		openRequest,
		menuBar,
		onMenuBar: (p: MenuBarPrefs) => {
			saveMenuBarPrefs(p);
			setMenuBar(p);
		},
		alerts,
		onAlerts: (p: AlertPrefs) => {
			saveAlertPrefs(p);
			setAlerts(p);
		},
	};
}

export function App() {
	const injected = window.__SCHEDEE_SNAPSHOT__ ?? null;
	const [live, store] = useLiveSnapshot(!injected);
	const [theme, themeChoice, setThemeChoice] = useTheme();
	const desktop = useDesktop(!injected && isDesktop(), live, store);
	const snapshot = injected ?? live;
	if (!snapshot) return null;
	return (
		<Schedee
			snapshot={snapshot}
			theme={theme}
			{...(window.__SCHEDEE_SELECT__
				? { initialSelectedId: window.__SCHEDEE_SELECT__ }
				: {})}
			themeChoice={themeChoice}
			onTheme={setThemeChoice}
			{...desktop}
			{...(store && !injected
				? {
						onCommit: (r: EditResult) =>
							void store.commit(r).then((queued) => {
								if (queued) void syncAll(store);
							}),
						onCalendarVisibility: (id: string, hidden: boolean) =>
							void store.setCalendarHidden(id, hidden),
						onAddAccount: () =>
							void addGoogleAccount(store).catch((e: unknown) =>
								console.warn("Adding the Google account failed:", e),
							),
						onReconnect: (id: string) =>
							void reconnectGoogleAccount(store, id).catch((e: unknown) =>
								console.warn("Signing in again failed:", e),
							),
						// iCloud and other CalDAV servers are desktop-only: browsers can't reach them.
						...(isDesktop()
							? {
									onAddCalDav: (login: CalDavLogin) =>
										addCalDavAccount(store, {
											...login,
											server: login.server ?? ICLOUD_SERVER,
										}).catch((e: unknown) => {
											console.warn("Adding the CalDAV account failed:", e);
											return false;
										}),
									onReconnectCalDav: (id: string, password: string) =>
										reconnectCalDavAccount(store, id, password).catch(
											(e: unknown) => {
												console.warn("Signing in again failed:", e);
												return false;
											},
										),
								}
							: {}),
						onRemoveAccount: (id: string) =>
							void removeAccount(store, id).catch((e: unknown) =>
								console.warn("Removing the account failed:", e),
							),
						onSubscribeFeed: (url: string) =>
							void subscribeFeed(store, url).catch((e: unknown) =>
								console.warn("Subscribing failed:", e),
							),
						onUnsubscribeFeed: (id: string) =>
							void unsubscribeFeed(store, id).catch((e: unknown) =>
								console.warn("Unsubscribing failed:", e),
							),
						onDismissDropped: (id: string) => void store.dismissDropped(id),
						onDone: (id: string, calendarId: string, at: string | null) =>
							void store.setDone(id, calendarId, at),
					}
				: {})}
			{...(window.__SCHEDEE_SCROLL_TOP__ === undefined
				? {}
				: { scrollTop: window.__SCHEDEE_SCROLL_TOP__ })}
		/>
	);
}
