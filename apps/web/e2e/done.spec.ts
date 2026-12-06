import { expect, type Page, test } from "@playwright/test";

const chip = (page: Page, text: string) =>
	page.locator(".sch-chip[data-event-id]", { hasText: text }).first();
const panel = (page: Page) => page.locator("[data-event-panel]");

/** Local "YYYY-MM-DDTHH:MM:00", `minutes` from now. */
const at = (minutes: number) => {
	const d = new Date(Date.now() + minutes * 60_000);
	const pad = (n: number) => String(n).padStart(2, "0");
	return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}:00`;
};

/** Opens the app with an event, by default one that started 15 minutes ago and runs 45 more. */
async function openWith(
	page: Page,
	calendarId: string,
	title: string,
	from = -15,
	to = 45,
) {
	await page.setViewportSize({ width: 1440, height: 900 });
	await page.goto("/");
	await page.locator("[data-schedee-ready]").waitFor();
	await page.evaluate(
		async (e) => {
			const req = indexedDB.open("schedee");
			const db: IDBDatabase = await new Promise((r) => {
				req.onsuccess = () => r(req.result);
			});
			const tx = db.transaction("events", "readwrite");
			tx.objectStore("events").put(e);
			await new Promise((r) => {
				tx.oncomplete = r;
			});
			db.close();
		},
		{
			id: `${calendarId}-now`,
			calendarId,
			title,
			start: at(from),
			end: at(to),
			allDay: false,
		},
	);
	await page.reload();
	await page.locator("[data-schedee-ready]").waitFor();
}

const titleColor = (page: Page, text: string) =>
	chip(page, text).evaluate((el) =>
		getComputedStyle(el).getPropertyValue("--chip-title"),
	);

test("a meeting marked done looks over, stays done, and can be undone", async ({
	page,
}) => {
	await openWith(page, "personal", "Retro");
	const live = await titleColor(page, "Retro");
	await chip(page, "Retro").click();
	await panel(page).getByRole("button", { name: "More actions" }).click();
	await page.getByRole("menuitem", { name: "Mark as done" }).click();
	await expect.poll(() => titleColor(page, "Retro")).not.toBe(live);
	const over = await titleColor(page, "Retro");

	await page.reload();
	await page.locator("[data-schedee-ready]").waitFor();
	expect(await titleColor(page, "Retro")).toBe(over);

	await chip(page, "Retro").click();
	await panel(page).getByRole("button", { name: "More actions" }).click();
	await page.getByRole("menuitem", { name: "Mark as not done" }).click();
	await expect.poll(() => titleColor(page, "Retro")).toBe(live);
});

test("someone else's meeting can be marked done but not deleted", async ({
	page,
}) => {
	await openWith(page, "birthdays", "Their sync");
	await chip(page, "Their sync").click();
	await expect(panel(page).getByLabel("Title")).toHaveAttribute("readonly", "");
	await panel(page).getByRole("button", { name: "More actions" }).click();
	await expect(
		page.getByRole("menuitem", { name: "Mark as done" }),
	).toBeVisible();
	await expect(page.getByRole("menuitem", { name: /Delete/ })).toHaveCount(0);
});

test("a meeting that ran over can still be marked done, for a while", async ({
	page,
}) => {
	await openWith(page, "personal", "Ran long", -50, -20);
	await chip(page, "Ran long").click();
	await panel(page).getByRole("button", { name: "More actions" }).click();
	await expect(
		page.getByRole("menuitem", { name: "Mark as done" }),
	).toBeVisible();
});

test("a meeting that ended hours ago can't be marked done", async ({
	page,
}) => {
	await openWith(page, "personal", "Long gone", -220, -190);
	await chip(page, "Long gone").click();
	await panel(page).getByRole("button", { name: "More actions" }).click();
	await expect(page.getByRole("menuitem", { name: /Delete/ })).toBeVisible();
	await expect(
		page.getByRole("menuitem", { name: "Mark as done" }),
	).toHaveCount(0);
});
