// The few pictures the interface uses, as inline SVG built from fixed paths.

const paths = {
  folder: "M2 4.5h4l1.5 1.5H14v6.5H2z",
  details: "M3 3h10v10H3zM5.5 6h5M5.5 8h5M5.5 10h3",
  plus: "M8 3v10M3 8h10",
  out: "M6 3h7v7M13 3L5 11",
  close: "M4 4l8 8M12 4l-8 8",
};

/** A 16 px outline icon by name. */
export function icon(name, size = 14) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("width", size);
  svg.setAttribute("height", size);
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", paths[name] || "");
  path.setAttribute("fill", "none");
  path.setAttribute("stroke", "currentColor");
  path.setAttribute("stroke-width", "1.3");
  svg.append(path);
  return svg;
}

/** "PBI" for "Product Backlog Item"; other kinds are short enough. */
export const kindLabel = (kind) => (kind === "Product Backlog Item" ? "PBI" : kind);

const letters = { epic: "E", feature: "F", "product backlog item": "P", "user story": "U", task: "T", bug: "B", issue: "I" };

/** The coloured letter that stands for a kind of work item. */
export function glyph(kind) {
  const letter = letters[String(kind).toLowerCase()] || String(kind).charAt(0).toUpperCase() || "?";
  const node = document.createElement("span");
  node.className = "g g-" + letter;
  node.textContent = letter;
  node.title = kind;
  return node;
}
