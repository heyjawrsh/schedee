/**
 * The desktop join panel: a small always-on-top window before a meeting with a call link. Rust
 * opens it with the meeting in the query string and closes it when the user picks a button.
 */
import "@schedee/ui";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import "./prompt.css";

const params = new URLSearchParams(location.search);
const meeting = {
	id: params.get("prompt") ?? "",
	title: params.get("title")?.trim() || "(No title)",
	start: Number(params.get("start")),
	color: params.get("color") ?? "#888888",
	join: params.get("join") ?? "call",
};

const theme = () => {
	try {
		const t = localStorage.getItem("schedee.theme");
		if (t === "light" || t === "dark") return t;
	} catch {}
	return matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
};

const clock = (ms: number) =>
	new Date(ms).toLocaleTimeString("en-US", {
		hour: "numeric",
		minute: "2-digit",
	});

/** "Starts in 4 min", "Starting now", "Started 2 min ago". */
function when(now: number) {
	const min = Math.round((meeting.start - now) / 60_000);
	if (min > 0) return `Starts in ${min} min`;
	if (min === 0) return "Starting now";
	return `Started ${-min} min ago`;
}

const act = (join: boolean) =>
	void invoke("prompt_act", { id: meeting.id, join }).catch((e: unknown) =>
		console.warn("Couldn't close the join panel:", e),
	);

export function Prompt() {
	const [now, setNow] = useState(Date.now);
	useEffect(() => {
		document.documentElement.dataset.theme = theme();
		const tick = setInterval(() => setNow(Date.now()), 10_000);
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") act(false);
		};
		addEventListener("keydown", onKey);
		return () => {
			clearInterval(tick);
			removeEventListener("keydown", onKey);
		};
	}, []);
	return (
		<div className="sch-prompt" data-tauri-drag-region>
			<span className="sch-prompt-bar" style={{ background: meeting.color }} />
			<div className="sch-prompt-text" data-tauri-drag-region>
				<div className="sch-prompt-title">{meeting.title}</div>
				<div className="sch-prompt-when">
					{when(now)} · {clock(meeting.start)}
				</div>
			</div>
			<div className="sch-prompt-actions">
				<button
					type="button"
					className="sch-prompt-dismiss"
					aria-label="Dismiss"
					onClick={() => act(false)}
				>
					×
				</button>
				<button
					type="button"
					className="sch-prompt-join"
					onClick={() => act(true)}
				>
					Join {meeting.join}
				</button>
			</div>
		</div>
	);
}
