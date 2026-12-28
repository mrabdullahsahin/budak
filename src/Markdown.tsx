import { marked, type Token, type Tokens } from "marked";
import { Fragment, type ReactNode, useMemo } from "react";
import { api } from "./api";
import { useText } from "./i18n";

const MAX_DEPTH = 24;

/**
 * Text from issues and comments. It comes from strangers, so it is turned into elements one by
 * one and never into HTML, and images become links: loading them would tell their server that
 * and when the text was read.
 */
export function Markdown({ text, base }: { text: string; base: string }) {
  const { t } = useText();
  const content = useMemo(() => {
    try {
      const tokens = marked.lexer(text, { gfm: true, breaks: true });
      return render(tokens, { base, image: t("image"), depth: 0 });
    } catch {
      return <p>{text}</p>;
    }
  }, [text, base, t]);
  return <div className="markdown">{content}</div>;
}

interface Context {
  base: string;
  image: string;
  depth: number;
  /** Set for what is inside a link, where an image cannot be one too. */
  linked?: boolean;
}

function render(tokens: Token[] | undefined, c: Context): ReactNode {
  if (c.depth > MAX_DEPTH) return tokens?.map((t) => t.raw).join("");
  const inner = { ...c, depth: c.depth + 1 };
  return tokens?.map((token, i) => <Fragment key={i}>{one(token, inner)}</Fragment>);
}

function one(token: Token, c: Context): ReactNode {
  switch (token.type) {
    case "space":
    case "def":
      return null;
    case "heading": {
      // The page has its own h1 and h2.
      const Tag = `h${Math.min(6, (token as Tokens.Heading).depth + 2)}` as "h3";
      return <Tag>{render(token.tokens, c)}</Tag>;
    }
    case "paragraph":
      return <p>{render(token.tokens, c)}</p>;
    case "text":
      return token.tokens ? render(token.tokens, c) : decode(token.text as string);
    case "escape":
      return decode(token.text as string);
    case "strong":
      return <strong>{render(token.tokens, c)}</strong>;
    case "em":
      return <em>{render(token.tokens, c)}</em>;
    case "del":
      return <del>{render(token.tokens, c)}</del>;
    case "codespan":
      return <code>{token.text}</code>;
    case "br":
      return <br />;
    case "hr":
      return <hr />;
    case "code":
      return (
        <pre tabIndex={0}>
          <code>{token.text}</code>
        </pre>
      );
    case "blockquote":
      return <blockquote>{render(token.tokens, c)}</blockquote>;
    case "link":
      return link(token.href as string, render(token.tokens, { ...c, linked: true }), c);
    case "image":
      return link(token.href as string, `${c.image}: ${decode(token.text as string) || fileName(token.href as string)}`, c);
    case "list": {
      const list = token as Tokens.List;
      const items = list.items.map((item, i) => (
        <li key={i} className={item.task ? "task" : undefined}>
          {item.task && <input type="checkbox" checked={item.checked ?? false} disabled readOnly />}
          {render(item.tokens.filter((t) => t.type !== "checkbox"), c)}
        </li>
      ));
      return list.ordered ? <ol start={Number(list.start) || 1}>{items}</ol> : <ul>{items}</ul>;
    }
    case "table": {
      const table = token as Tokens.Table;
      const cell = (x: Tokens.TableCell, i: number, Tag: "th" | "td") => (
        <Tag key={i} style={{ textAlign: table.align[i] ?? undefined }}>
          {render(x.tokens, c)}
        </Tag>
      );
      return (
        <div className="table" tabIndex={0}>
          <table>
            <thead>
              <tr>{table.header.map((x, i) => cell(x, i, "th"))}</tr>
            </thead>
            <tbody>
              {table.rows.map((row, r) => (
                <tr key={r}>{row.map((x, i) => cell(x, i, "td"))}</tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    }
    case "html":
      return html(token.raw, c);
    default:
      return token.raw;
  }
}

/** Longer ones are shown as they are, so that nobody's text can keep the app busy. */
const MAX_HTML = 100_000;

/** Keeps what people read in HTML: its text, line breaks and pictures. */
function html(source: string, c: Context): ReactNode {
  if (source.length > MAX_HTML) return source;
  const parts = source.replace(/<!--[\s\S]*?(-->|$)/g, "").split(/(<img\b[^<>]*>|<br\s*\/?>)/i);
  return parts.map((part, i) => {
    if (/^<br/i.test(part)) return <br key={i} />;
    if (/^<img/i.test(part)) {
      const attribute = (name: string) => new RegExp(`\\b${name}\\s*=\\s*["']?([^"'>]*)`, "i").exec(part)?.[1] ?? "";
      const src = decode(attribute("src"));
      return <Fragment key={i}>{link(src, `${c.image}: ${decode(attribute("alt")) || fileName(src)}`, c)}</Fragment>;
    }
    return decode(part.replace(/<\/?[a-z][^<>]*>/gi, "")).replace(/^\n+|\n+$/g, "");
  });
}

function link(href: string, content: ReactNode, { base, linked }: Context): ReactNode {
  const url = webAddress(href, base);
  if (!url || linked) return content;
  return (
    <a
      href={url}
      title={url}
      onClick={(e) => {
        e.preventDefault();
        void api.openUrl(url);
      }}
      // A middle click would open the page inside the app window.
      onAuxClick={(e) => e.preventDefault()}
    >
      {content}
    </a>
  );
}

/** Null for everything that is not a web page, such as `javascript:` or a file. */
export function webAddress(href: string, base: string): string | null {
  try {
    // GitLab keeps uploaded files inside the project, but writes their address without it.
    const [project, rest] = base.split("/-/");
    const full = rest !== undefined && href.startsWith("/uploads/") ? project + href : href;
    const url = new URL(decode(full), base || undefined);
    return url.protocol === "https:" || url.protocol === "http:" ? url.href : null;
  } catch {
    return null;
  }
}

const fileName = (href: string) => href.split(/[?#]/)[0]!.split("/").pop() ?? "";

/** `&amp;` and the like. The parsed document is never shown, so nothing in it can run. */
function decode(text: string): string {
  if (!text.includes("&")) return text;
  const safe = text.replace(/</g, "&lt;");
  return new DOMParser().parseFromString(safe, "text/html").documentElement.textContent ?? text;
}
