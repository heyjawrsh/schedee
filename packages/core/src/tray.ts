import { Temporal } from "temporal-polyfill";
import { expandEvents } from "./expand";
import type { CalendarSnapshot, Conference } from "./model";

/** One event for the menu bar item, with absolute times so it can keep counting on its own. */
export interface TrayEvent {
	id: string;
	calendarId: string;
	title: string;
	/** Epoch milliseconds. */
	start: number;
	end: number;
	color: string;
	join?: string;
	joinLabel?: string;
	going: boolean;
	/** Minutes before start to remind, from the event or else its calendar's defaults. */
	reminders: number[];
	/** Has someone else on it, so it counts as a meeting for the join prompt. */
	meeting: boolean;
}

const JOIN: Record<Conference["kind"], string> = {
	zoom: "Zoom",
	meet: "Google Meet",
	teams: "Teams",
	other: "call",
};

/**
 * Timed events from a few hours ago through tomorrow, for the menu bar: skips all-day events,
 * hidden calendars, declined invites and meetings marked done. `going` holds the ones the user
 * said are still going.
 */
export function trayEvents(
	snapshot: Pick<
		CalendarSnapshot,
		"now" | "timeZone" | "accounts" | "events" | "done"
	>,
	going: ReadonlySet<string> = new Set(),
): TrayEvent[] {
	const zone = snapshot.timeZone;
	const today = Temporal.PlainDateTime.from(snapshot.now).toPlainDate();
	const calendars = new Map(
		snapshot.accounts.flatMap((a) => a.calendars.map((c) => [c.id, c])),
	);
	const ms = (t: string) =>
		Temporal.PlainDateTime.from(t).toZonedDateTime(zone).epochMilliseconds;
	const from = Temporal.PlainDateTime.from(snapshot.now)
		.toZonedDateTime(zone)
		.subtract({ hours: 4 }).epochMilliseconds;
	return expandEvents(
		snapshot.events,
		{ start: today.subtract({ days: 1 }), end: today.add({ days: 2 }) },
		zone,
	)
		.filter((i) => {
			const cal = calendars.get(i.calendarId);
			return (
				!i.allDay &&
				!!cal &&
				!cal.hidden &&
				i.status !== "cancelled" &&
				i.rsvp !== "declined" &&
				!snapshot.done?.[i.id]
			);
		})
		.map((i) => ({
			id: i.id,
			calendarId: i.calendarId,
			title: i.title,
			start: ms(i.start),
			end: ms(i.end),
			color: calendars.get(i.calendarId)?.color ?? "#888888",
			...(i.conference
				? { join: i.conference.url, joinLabel: JOIN[i.conference.kind] }
				: {}),
			going: going.has(i.id),
			reminders:
				i.reminders ?? calendars.get(i.calendarId)?.defaultReminders ?? [],
			meeting: !!i.attendees?.some((a) => !a.self && !a.resource),
		}))
		.filter((e) => e.end > from)
		.sort((a, b) => a.start - b.start || a.end - b.end);
}
