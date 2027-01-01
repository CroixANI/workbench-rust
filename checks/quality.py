"""Code rules that rustfmt and clippy do not cover. Run from the repository root: python3 checks/quality.py

  1. No source file is longer than MAX_LINES lines.
  2. No comments inside Rust function bodies. Say it with names, or in the `///` documentation above the function.

Exits with 1 and a list of places when a rule is broken. `python3 checks/quality.py --self-test` checks the checker.
"""
import pathlib
import re
import sys

MAX_LINES = 1000
SOURCES = ["crates/**/*.rs", "ui/*.js", "ui/*.css", "ui/*.html", "checks/*.py", "stages/*.md"]

RAW_STRING = re.compile(r'b?r(#*)"')
CHAR_LITERAL = re.compile(r"'(\\.[^']*|[^'\\])'")
WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


def comments_in_functions(text):
    """Line numbers of `//` and `/* */` comments that sit inside a function body."""
    found = []
    blocks = []  # one entry per open `{`: does it open a function body?
    awaiting_body = False  # seen `fn name`, its `{` has not come yet
    after_fn = False  # the previous word was `fn`
    line = 1
    i = 0
    while i < len(text):
        c = text[i]
        two = text[i : i + 2]
        if c == "\n":
            line += 1
            i += 1
        elif two == "//":
            end = text.find("\n", i)
            end = len(text) if end < 0 else end
            if any(blocks):
                found.append(line)
            i = end
        elif two == "/*":
            end = text.find("*/", i + 2)
            end = len(text) if end < 0 else end + 2
            if any(blocks):
                found.append(line)
            line += text.count("\n", i, end)
            i = end
        elif c == '"' or (c == "b" and two == 'b"'):
            i += 2 if c == "b" else 1
            while i < len(text) and text[i] != '"':
                if text[i] == "\\":
                    i += 1
                if i < len(text) and text[i] == "\n":
                    line += 1
                i += 1
            i += 1
        elif c in "rb" and RAW_STRING.match(text, i) and not (i and (text[i - 1].isalnum() or text[i - 1] == "_")):
            opening = RAW_STRING.match(text, i)
            closing = '"' + opening.group(1)
            end = text.find(closing, opening.end())
            end = len(text) if end < 0 else end + len(closing)
            line += text.count("\n", i, end)
            i = end
        elif c == "'":
            literal = CHAR_LITERAL.match(text, i)
            i = literal.end() if literal else i + 1  # otherwise a lifetime: 'a
        elif c.isalpha() or c == "_":
            word = WORD.match(text, i).group()
            if after_fn:
                awaiting_body = True  # `fn name`; `fn(` is a function pointer type
            after_fn = word == "fn"
            i += len(word)
        else:
            if not c.isspace():
                after_fn = False
            if c == "{":
                blocks.append(awaiting_body)
                awaiting_body = False
            elif c == "}" and blocks:
                blocks.pop()
            elif c == ";":
                awaiting_body = False  # a declaration without a body
            i += 1
    return found


def problems(root):
    out = []
    files = sorted({path for pattern in SOURCES for path in root.glob(pattern)})
    for path in files:
        text = path.read_text(encoding="utf-8")
        name = path.relative_to(root).as_posix()
        count = text.count("\n") + (0 if text.endswith("\n") or not text else 1)
        if count > MAX_LINES:
            out.append(f"{name}: {count} lines, the limit is {MAX_LINES}")
        if path.suffix == ".rs":
            out += [f"{name}:{n}: comment inside a function" for n in comments_in_functions(text)]
    return out, len(files)


SELF_TEST = r'''
// 2: allowed, outside any function
/// 3: documentation
struct S { build: fn(u8) -> u8 } // 4: allowed, a function pointer type is not a function
trait T { fn declared(&self); } // 5: allowed, no body
impl S {
    // 7: allowed, between functions
    fn lifetimes<'a>(x: &'a str) -> &'a str {
        let url = "http://example.com/*not a comment*/"; let c = '"'; let d = '\''; let e = '{';
        let raw = r#"// not a comment "quoted" { "#; let bytes = b"//";
        x // 11: reported
    }
    fn nested() { let f = || { /* 13: reported */ 1 }; }
}
fn after() {
    // 16: reported
}
// 18: allowed
'''


def self_test():
    got = comments_in_functions(SELF_TEST)
    assert got == [11, 13, 16], got
    print("self-test passed")


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        self_test()
        sys.exit(0)
    found, checked = problems(pathlib.Path(__file__).resolve().parent.parent)
    for problem in found:
        print(problem)
    print(f"{checked} files checked, {len(found)} problems")
    sys.exit(1 if found else 0)
