// The only module that talks to the server.

import { notice } from "./dom.js";

const token = new URLSearchParams(location.search).get("token") || "";

export const hasToken = () => token !== "";

/** GET when `body` is omitted, POST with JSON otherwise. Throws with the server's message. */
export async function api(path, body) {
  const response = await fetch("/api/" + path, {
    method: body === undefined ? "GET" : "POST",
    headers: { "X-Workbench-Token": token, "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(data.error || "Request failed (" + response.status + ")");
  // An action that worked makes the last reported problem old news.
  if (body !== undefined) notice("");
  return data;
}

/** Live events from every session. The browser reconnects by itself. */
export function subscribe({ onEvent, onOpen, onError }) {
  const source = new EventSource("/api/events?token=" + encodeURIComponent(token));
  source.onmessage = (message) => onEvent(JSON.parse(message.data));
  source.onopen = onOpen;
  source.onerror = onError;
}
