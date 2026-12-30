// @vitest-environment happy-dom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, test } from "vitest";
import { Markdown, webAddress } from "./Markdown";

const BASE = "https://github.com/a/b/issues/1";

async function html(text: string): Promise<HTMLElement> {
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  const at = document.createElement("div");
  await act(async () => createRoot(at).render(<Markdown text={text} base={BASE} />));
  return at.firstElementChild as HTMLElement;
}

test("formats what people use", async () => {
  const at = await html(
    "# Title\n\nSome **bold**, *soft*, ~~old~~ and `a < b && c`.\nNext line\n\n- [x] done\n- [ ] open\n\n3. three\n4. four\n\n> quoted\n\n```js\nif (a < b) {}\n```\n\n| a | b |\n| - | -: |\n| 1 | **2** |",
  );
  expect(at.querySelector("h3")!.textContent).toBe("Title");
  expect(at.querySelector("strong")!.textContent).toBe("bold");
  expect(at.querySelector("p code")!.textContent).toBe("a < b && c");
  expect(at.querySelectorAll("br")).toHaveLength(1);
  const boxes = [...at.querySelectorAll<HTMLInputElement>("li input")];
  expect(boxes.map((b) => [b.checked, b.disabled])).toEqual([[true, true], [false, true]]);
  expect(at.querySelector("ol")!.getAttribute("start")).toBe("3");
  expect(at.querySelector("blockquote")!.textContent).toContain("quoted");
  expect(at.querySelector("pre")!.textContent).toBe("if (a < b) {}");
  expect([...at.querySelectorAll("td")].map((c) => c.textContent)).toEqual(["1", "2"]);
});

test("nothing from a stranger runs or loads", async () => {
  const at = await html(
    [
      "<script>alert(1)</script>", '<img src="https://track.example/x.png" onerror="alert(1)">', "<iframe src=https://x></iframe>",
      "[click](javascript:alert(1))", "[file](file:///etc/passwd)", "[data](data:text/html,x)", "![pixel](https://track.example/p.gif)",
      "<a href='javascript:alert(1)' onclick='alert(1)'>a</a>", "<style>body{display:none}</style>", "&lt;b&gt;",
    ].join("\n\n"),
  );
  expect(at.querySelectorAll("script, img, iframe, style, object, embed, form")).toHaveLength(0);
  const links = [...at.querySelectorAll("a")].map((a) => a.getAttribute("href"));
  expect(links).toEqual(["https://track.example/x.png", "https://track.example/p.gif"]);
  expect(at.innerHTML).not.toMatch(/ on\w+=/);
  expect(at.textContent).toContain("Image: pixel");
  expect(at.textContent).toContain("<b>");
});

test("keeps the text of HTML and hides its comments", async () => {
  const at = await html("<!-- fill in\n\nthis form -->\n<details><summary>Log</summary>\n\nline **one**\n\n</details>\n\na<br>b &amp; c &copy;");
  expect(at.textContent).not.toContain("fill in");
  expect(at.textContent).toContain("Log");
  expect(at.querySelector("strong")!.textContent).toBe("one");
  expect(at.querySelector("br")).not.toBeNull();
  expect(at.textContent).toContain("b & c ©");
});

test("addresses", () => {
  expect(webAddress("../wiki/x", BASE)).toBe("https://github.com/a/b/wiki/x");
  expect(webAddress("https://x.y/?a=1&amp;b=2", BASE)).toBe("https://x.y/?a=1&b=2");
  expect(webAddress("/up", "")).toBeNull();
  const gitlab = "https://git.example.com/sub/g/p/-/issues/1";
  expect(webAddress("/uploads/abc/i.png", gitlab)).toBe("https://git.example.com/sub/g/p/uploads/abc/i.png");
  expect(webAddress("/other", gitlab)).toBe("https://git.example.com/other");
  for (const bad of ["javascript:alert(1)", "JaVaScRiPt:alert(1)", "java&#115;cript:alert(1)", "file:///x", "mailto:a@b.c", "\u0001javascript:x"]) {
    expect(webAddress(bad, BASE), bad).toBeNull();
  }
});

test("a badge is one link", async () => {
  const at = await html("[![Build](https://x.y/b.svg)](https://x.y/ci)");
  expect([...at.querySelectorAll("a")].map((a) => a.getAttribute("href"))).toEqual(["https://x.y/ci"]);
  expect(at.textContent).toBe("Image: Build");
});

test("long broken HTML does not keep the app busy", async () => {
  const start = performance.now();
  await html("<div\n" + "<a".repeat(120_000));
  await html("<div\n" + "<img ".repeat(15_000));
  await html("<div\n" + "<!--".repeat(20_000));
  expect(performance.now() - start).toBeLessThan(1500);
});

test("deep nesting and broken input do not crash", async () => {
  expect((await html(">".repeat(3000) + " x")).textContent).toContain("x");
  expect((await html("[".repeat(3000))).textContent).toContain("[");
  expect((await html("- ".repeat(500) + "x")).textContent).toContain("x");
  expect((await html("")).textContent).toBe("");
});
