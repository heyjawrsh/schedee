import { describe, expect, it } from "vitest";
import type { CalendarEvent, CalendarSnapshot } from "./model";
import { trayEvents } from "./tray";

const ev = (
	id: string,
	start: string,
	end: string,
	more: Partial<CalendarEvent> = {},
): CalendarEvent => ({
	id,
	calendarId: "work",
	title: id,
	start,
	end,
	allDay: false,
	...more,
});

const snap = (
	events: CalendarEvent[],
	more: Partial<CalendarSnapshot> = {},
) => ({
	now: "2026-03-10T10:00:00",
	timeZone: "UTC",
	accounts: [
		{
			id: "a",
			label: "ada@example.com",
			calendars: [
				{ id: "work", name: "Work", color: "#3366cc" },
				{ id: "off", name: "Hidden", color: "#cc3333", hidden: true },
			],
		},
	],
	events,
	...more,
});

describe("trayEvents", () => {
	it("lists timed events from today and tomorrow in order, with absolute times", () => {
		const list = trayEvents(
			snap([
				ev("later", "2026-03-11T09:00:00", "2026-03-11T09:30:00"),
				ev("now", "2026-03-10T09:45:00", "2026-03-10T10:30:00"),
				ev("far", "2026-03-13T09:00:00", "2026-03-13T10:00:00"),
				ev("gone", "2026-03-10T04:00:00", "2026-03-10T05:00:00"),
			]),
		);
		expect(list.map((e) => e.id)).toEqual(["now", "later"]);
		expect(list[0]).toMatchObject({
			start: Date.UTC(2026, 2, 10, 9, 45),
			end: Date.UTC(2026, 2, 10, 10, 30),
			color: "#3366cc",
			going: false,
		});
	});

	it("skips all-day, hidden, declined, cancelled and done events", () => {
		const list = trayEvents(
			snap(
				[
					ev("allday", "2026-03-10", "2026-03-11", { allDay: true }),
					ev("hidden", "2026-03-10T11:00:00", "2026-03-10T12:00:00", {
						calendarId: "off",
					}),
					ev("declined", "2026-03-10T11:00:00", "2026-03-10T12:00:00", {
						rsvp: "declined",
					}),
					ev("cancelled", "2026-03-10T11:00:00", "2026-03-10T12:00:00", {
						status: "cancelled",
					}),
					ev("done", "2026-03-10T09:30:00", "2026-03-10T10:30:00"),
					ev("kept", "2026-03-10T11:00:00", "2026-03-10T12:00:00"),
				],
				{ done: { done: "2026-03-10T09:50:00" } },
			),
		);
		expect(list.map((e) => e.id)).toEqual(["kept"]);
	});

	it("reminds at the event's times, or else its calendar's defaults", () => {
		const s = snap([
			ev("own", "2026-03-10T11:00:00", "2026-03-10T12:00:00", {
				reminders: [5],
			}),
			ev("none", "2026-03-10T11:00:00", "2026-03-10T12:00:00", {
				reminders: [],
			}),
			ev("default", "2026-03-10T11:00:00", "2026-03-10T12:00:00"),
		]);
		const work = s.accounts[0]?.calendars[0];
		if (work) work.defaultReminders = [10];
		expect(trayEvents(s).map((e) => [e.id, e.reminders])).toEqual([
			["own", [5]],
			["none", []],
			["default", [10]],
		]);
	});

	it("counts events with other people on them as meetings", () => {
		const list = trayEvents(
			snap([
				ev("solo", "2026-03-10T11:00:00", "2026-03-10T12:00:00", {
					attendees: [{ email: "ada@example.com", self: true }],
				}),
				ev("room", "2026-03-10T11:00:00", "2026-03-10T12:00:00", {
					attendees: [{ email: "room@example.com", resource: true }],
				}),
				ev("sync", "2026-03-10T11:00:00", "2026-03-10T12:00:00", {
					attendees: [
						{ email: "ada@example.com", self: true },
						{ email: "grace@example.com" },
					],
				}),
			]),
		);
		expect(list.map((e) => [e.id, e.meeting])).toEqual([
			["solo", false],
			["room", false],
			["sync", true],
		]);
	});

	it("carries the call link and what's still going", () => {
		const [e] = trayEvents(
			snap([
				ev("call", "2026-03-10T09:00:00", "2026-03-10T09:30:00", {
					conference: { kind: "meet", url: "https://meet.example.com/abc" },
				}),
			]),
			new Set(["call"]),
		);
		expect(e).toMatchObject({
			join: "https://meet.example.com/abc",
			joinLabel: "Google Meet",
			going: true,
		});
	});
});
