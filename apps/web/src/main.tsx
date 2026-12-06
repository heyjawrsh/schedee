import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./index.css";
import { Prompt } from "./Prompt";

const root = document.getElementById("root");
if (!root) throw new Error("#root missing from index.html");

createRoot(root).render(
	<StrictMode>
		{new URLSearchParams(location.search).has("prompt") ? <Prompt /> : <App />}
	</StrictMode>,
);
