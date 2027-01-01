// Tiny DOM helpers shared by every module.

export const $ = (id) => document.getElementById(id);

/** Create an element. Text is always set as text, never as HTML. */
export function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

/** A link that opens in a new tab. Only web addresses become links. */
export function link(url, text) {
  if (typeof url !== "string" || !url.startsWith("https://")) return null;
  const node = el("a", "", text);
  node.href = url;
  node.target = "_blank";
  node.rel = "noopener noreferrer";
  return node;
}

/** The one place problems are shown to the user. Empty text clears it. */
export function notice(text) {
  $("notice").textContent = text || "";
}
