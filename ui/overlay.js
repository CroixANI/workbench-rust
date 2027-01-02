// Things that float above the page: dialogs, popovers and the context menu.
// Only one is open at a time; Escape or a click outside closes it.

import { $, el } from "./dom.js";

const layer = $("layer");
let onClose = null;

export function closeOverlay() {
  layer.replaceChildren();
  const done = onClose;
  onClose = null;
  done?.();
}

export const overlayOpen = () => layer.childElementCount > 0;

/** A centred dialog over a dimmed page. Returns the card to fill in. */
export function dialog(className, closed) {
  closeOverlay();
  onClose = closed || null;
  const scrim = el("div", "scrim");
  const card = el("div", "card dialog " + (className || ""));
  card.setAttribute("role", "dialog");
  card.setAttribute("aria-modal", "true");
  scrim.onmousedown = (e) => e.target === scrim && closeOverlay();
  scrim.append(card);
  layer.append(scrim);
  return card;
}

/** A card next to `anchor`: below it when there is room, above it otherwise. */
export function popover(anchor, className) {
  closeOverlay();
  const catcher = el("div", "catcher");
  const card = el("div", "card popover " + (className || ""));
  catcher.onmousedown = (e) => e.target === catcher && closeOverlay();
  catcher.append(card);
  layer.append(catcher);
  queueMicrotask(() => place(card, anchor.getBoundingClientRect()));
  return card;
}

function place(card, rect) {
  const { innerWidth: width, innerHeight: height } = window;
  const box = card.getBoundingClientRect();
  const below = rect.bottom + 4 + box.height <= height;
  const top = below ? rect.bottom + 4 : Math.max(8, rect.top - 4 - box.height);
  const left = Math.min(Math.max(8, rect.left), Math.max(8, width - box.width - 8));
  card.style.top = top + "px";
  card.style.left = left + "px";
}

/** A context menu at a point. `entries`: [{label, run, danger?}]. */
export function menu(x, y, entries) {
  const card = popover({ getBoundingClientRect: () => ({ left: x, right: x, top: y, bottom: y }) }, "menu");
  card.setAttribute("role", "menu");
  for (const entry of entries) {
    const item = el("button", "row" + (entry.danger ? " danger" : ""), entry.label);
    item.type = "button";
    item.setAttribute("role", "menuitem");
    item.onclick = () => {
      closeOverlay();
      entry.run();
    };
    card.append(item);
  }
  card.querySelector("button")?.focus();
}

/** A button for dialogs and forms. */
export function button(label, className, run) {
  const node = el("button", "btn " + (className || ""), label);
  node.type = "button";
  node.onclick = run;
  return node;
}
