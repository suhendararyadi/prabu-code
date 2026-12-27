export type TokenKind = "plain" | "kw" | "str" | "cmt" | "num" | "type";

export interface CodeToken {
  kind: TokenKind;
  text: string;
}

const KEYWORDS = new Set([
  "as", "async", "await", "break", "case", "catch", "class", "const", "continue",
  "crate", "default", "defer", "def", "do", "elif", "else", "enum", "export",
  "extends", "false", "finally", "fn", "for", "from", "fun", "func", "function",
  "go", "if", "impl", "import", "in", "interface", "is", "lambda", "let", "loop",
  "match", "mod", "mut", "new", "nil", "none", "None", "not", "null", "or",
  "package", "private", "pub", "public", "raise", "ref", "return", "self", "Self",
  "static", "struct", "super", "switch", "throw", "trait", "true", "True", "False",
  "try", "type", "typeof", "unsafe", "use", "val", "var", "void", "where", "while",
  "yield", "and", "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE",
  "SET", "DELETE", "CREATE", "TABLE", "INDEX", "AND", "OR", "ORDER", "BY", "LIMIT",
]);

function isWordStart(ch: string): boolean {
  return (ch >= "a" && ch <= "z") || (ch >= "A" && ch <= "Z") || ch === "_" || ch === "$";
}

function isWordChar(ch: string): boolean {
  return isWordStart(ch) || (ch >= "0" && ch <= "9");
}

function isDigit(ch: string): boolean {
  return ch >= "0" && ch <= "9";
}

/**
 * Lightweight zero-dependency single-line tokenizer tuned for calm monochrome themes.
 */
export function highlightCodeLine(line: string, lang = ""): CodeToken[] {
  if (!line || line.length > 600) {
    return [{ kind: "plain", text: line }];
  }
  const lowLang = lang.toLowerCase();
  const hashComment =
    lowLang === "py" ||
    lowLang === "python" ||
    lowLang === "sh" ||
    lowLang === "bash" ||
    lowLang === "zsh" ||
    lowLang === "yaml" ||
    lowLang === "yml" ||
    lowLang === "toml" ||
    lowLang === "rb";
  const sqlComment = lowLang === "sql";

  const tokens: CodeToken[] = [];
  let i = 0;

  const push = (kind: TokenKind, text: string) => {
    if (!text) return;
    const prev = tokens[tokens.length - 1];
    if (prev && prev.kind === kind) {
      prev.text += text;
    } else {
      tokens.push({ kind, text });
    }
  };

  while (i < line.length) {
    const ch = line[i];
    const next = line[i + 1] || "";

    // Line comments
    if ((ch === "/" && next === "/") || (sqlComment && ch === "-" && next === "-") || (hashComment && ch === "#")) {
      push("cmt", line.slice(i));
      break;
    }
    // Inline /* ... */ comment
    if (ch === "/" && next === "*") {
      const end = line.indexOf("*/", i + 2);
      if (end >= 0) {
        push("cmt", line.slice(i, end + 2));
        i = end + 2;
      } else {
        push("cmt", line.slice(i));
        break;
      }
      continue;
    }
    // Strings
    if (ch === "\"" || ch === "'" || ch === "`") {
      const quote = ch;
      let j = i + 1;
      while (j < line.length) {
        if (line[j] === "\\") {
          j += 2;
          continue;
        }
        if (line[j] === quote) {
          j += 1;
          break;
        }
        j += 1;
      }
      push("str", line.slice(i, j));
      i = j;
      continue;
    }
    // Numbers
    if (isDigit(ch) && (i === 0 || !isWordChar(line[i - 1]))) {
      let j = i + 1;
      while (j < line.length && (isDigit(line[j]) || line[j] === "." || line[j] === "_" || line[j] === "x" || line[j] === "X" || (line[j] >= "a" && line[j] <= "f") || (line[j] >= "A" && line[j] <= "F"))) {
        j += 1;
      }
      push("num", line.slice(i, j));
      i = j;
      continue;
    }
    // Identifiers / keywords / PascalCase types
    if (isWordStart(ch)) {
      let j = i + 1;
      while (j < line.length && isWordChar(line[j])) j += 1;
      const word = line.slice(i, j);
      if (KEYWORDS.has(word)) {
        push("kw", word);
      } else if (word.length > 1 && word[0] >= "A" && word[0] <= "Z" && word.toUpperCase() !== word) {
        push("type", word);
      } else {
        push("plain", word);
      }
      i = j;
      continue;
    }

    push("plain", ch);
    i += 1;
  }

  return tokens;
}
