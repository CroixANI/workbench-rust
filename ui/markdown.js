// A small Markdown renderer with no dependencies. Everything is escaped first,
// so model output can never inject HTML. Covers what chat answers use most:
// paragraphs, headings, lists, bold, inline code, fenced code, http(s) links.

const escape = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));

function inline(source) {
  return escape(source)
    .split(/(`[^`]+`)/)
    .map((part, i) =>
      i % 2
        ? "<code>" + part.slice(1, -1) + "</code>"
        : part
            .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
            .replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>'),
    )
    .join("");
}

function blocks(text) {
  let out = "";
  let paragraph = [];
  let list = null;
  const endParagraph = () => {
    if (paragraph.length) out += "<p>" + paragraph.map(inline).join("<br>") + "</p>";
    paragraph = [];
  };
  const endList = () => {
    if (list) out += "</" + list + ">";
    list = null;
  };
  for (const line of text.split("\n")) {
    const heading = line.match(/^#{1,6}\s+(.*)$/);
    const item = line.match(/^\s*(?:([-*])|(\d+)[.)])\s+(.*)$/);
    if (heading) {
      endParagraph();
      endList();
      out += "<h3>" + inline(heading[1]) + "</h3>";
    } else if (item) {
      endParagraph();
      const kind = item[1] ? "ul" : "ol";
      if (list !== kind) {
        endList();
        out += "<" + kind + ">";
        list = kind;
      }
      out += "<li>" + inline(item[3]) + "</li>";
    } else if (!line.trim()) {
      endParagraph();
      endList();
    } else {
      endList();
      paragraph.push(line);
    }
  }
  endParagraph();
  endList();
  return out;
}

export function markdown(source) {
  return source
    .split("```")
    .map((part, i) => {
      if (i % 2 === 0) return blocks(part);
      const newline = part.indexOf("\n");
      return "<pre><code>" + escape(newline >= 0 ? part.slice(newline + 1) : part) + "</code></pre>";
    })
    .join("");
}
