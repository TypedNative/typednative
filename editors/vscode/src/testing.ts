/**
 * Lexical discovery of TypedNative `@test` functions for the VS Code Testing
 * API (Phase 56 rev 48).
 *
 * The compiler is authoritative (`tn test` re-scans and validates the file);
 * this module only populates the Test Explorer. It skips comments and string
 * literals, expands nested `@group_attr` wrappers, accepts the optional
 * `name = "..."` argument and mirrors the
 * compiler's default display name (`<file-stem>::<function>`), so the run
 * profile can pass `--filter <display> --exact` to `tn test`.
 */

export interface NativeTest {
  /** The declared function name. */
  name: string;
  /** The display name `tn test --filter ... --exact` selects. */
  display: string;
  /** Zero-based line of the function name. */
  line: number;
  /** Zero-based UTF-16 column of the function name. */
  character: number;
}

/** The `tn test` invocation that runs exactly one discovered test. */
export function nativeTestArgs(file: string, display: string): string[] {
  return ["test", "--filter", display, "--exact", file];
}

function isIdentStart(character: string): boolean {
  return (
    (character >= "A" && character <= "Z") ||
    (character >= "a" && character <= "z") ||
    character === "_"
  );
}

function isIdentContinue(character: string): boolean {
  return isIdentStart(character) || (character >= "0" && character <= "9");
}

function readIdent(text: string, start: number): { name: string; end: number } {
  if (start >= text.length || !isIdentStart(text[start])) {
    return { name: "", end: start };
  }
  let end = start + 1;
  while (end < text.length && isIdentContinue(text[end])) {
    end++;
  }
  return { name: text.slice(start, end), end };
}

function skipLineComment(text: string, start: number): number {
  let index = start + 2;
  while (index < text.length && text[index] !== "\n") {
    index++;
  }
  return index;
}

function skipBlockComment(text: string, start: number): number {
  let depth = 1;
  let index = start + 2;
  while (index < text.length && depth > 0) {
    const pair = text.slice(index, index + 2);
    if (pair === "/*" || pair === "*/") {
      depth += pair === "/*" ? 1 : -1;
      index += 2;
    } else {
      index++;
    }
  }
  return index;
}

/** Skips a quoted literal; an unterminated literal runs to the end. */
function skipString(text: string, start: number): number {
  const quote = text[start];
  let index = start + 1;
  while (index < text.length) {
    const character = text[index];
    if (character === "\\") {
      index += 2;
      continue;
    }
    if (character === quote) {
      return index + 1;
    }
    index++;
  }
  return text.length;
}

/** Skips whitespace and both comment forms. */
function skipTrivia(text: string, start: number): number {
  let index = start;
  for (;;) {
    while (index < text.length && text[index] <= " ") {
      index++;
    }
    if (text[index] === "/" && text[index + 1] === "/") {
      index = skipLineComment(text, index);
      continue;
    }
    if (text[index] === "/" && text[index + 1] === "*") {
      index = skipBlockComment(text, index);
      continue;
    }
    return index;
  }
}

/** The raw contents of a double-quoted literal and the offset after it. */
function readStringLiteral(
  text: string,
  start: number,
): { value: string; end: number } | undefined {
  if (text[start] !== '"') {
    return undefined;
  }
  let value = "";
  let index = start + 1;
  while (index < text.length) {
    const character = text[index];
    if (character === "\\") {
      value += character;
      if (index + 1 < text.length) {
        value += text[index + 1];
      }
      index += 2;
      continue;
    }
    if (character === '"') {
      return { value, end: index + 1 };
    }
    value += character;
    index++;
  }
  return undefined;
}

function unescape(raw: string): string | undefined {
  let valid = true;
  const value = raw.replace(/\\(x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)/gs, (_match, escaped: string) => {
    if (escaped.startsWith("x") && escaped.length === 3) {
      return String.fromCodePoint(parseInt(escaped.slice(1), 16));
    }
    if (escaped.startsWith("u{")) {
      const scalar = parseInt(escaped.slice(2, -1), 16);
      if (scalar <= 0x10ffff && !(scalar >= 0xd800 && scalar <= 0xdfff)) {
        return String.fromCodePoint(scalar);
      }
    }
    switch (escaped) {
      case "n":
        return "\n";
      case "t":
        return "\t";
      case "r":
        return "\r";
      case "0":
        return "\0";
      case "'":
      case "`":
      case "$":
      case '"':
        return escaped;
      case "\\":
        return "\\";
      default:
        valid = false;
        return "";
    }
  });
  return valid ? value : undefined;
}

function positionAt(text: string, index: number): { line: number; character: number } {
  let line = 0;
  let lineStart = 0;
  for (let cursor = 0; cursor < index; cursor++) {
    if (text[cursor] === "\n") {
      line++;
      lineStart = cursor + 1;
    }
  }
  return { line, character: index - lineStart };
}

/** Skips an ordinary attribute's arguments without interpreting embedded attributes. */
function skipArguments(text: string, start: number): number {
  let depth = 0;
  let cursor = start;
  while (cursor < text.length) {
    cursor = skipTrivia(text, cursor);
    const character = text[cursor];
    if (character === '"' || character === "'" || character === "`") {
      cursor = skipString(text, cursor);
      continue;
    }
    if (character === "(") {
      depth++;
    } else if (character === ")") {
      depth--;
      if (depth === 0) {
        return cursor + 1;
      }
    }
    cursor++;
  }
  return text.length;
}

/** Reads an attribute sequence, flattening group wrappers in lexical order. */
function readAttributes(text: string, start: number): {
  end: number;
  test?: { custom?: string };
} {
  let cursor = start;
  let groups = 0;
  let test: { custom?: string } | undefined;
  while (text[cursor] === "@") {
    const attribute = readIdent(text, cursor + 1);
    cursor = skipTrivia(text, attribute.end);
    if (attribute.name === "group_attr" && text[cursor] === "(") {
      groups++;
      cursor = skipTrivia(text, cursor + 1);
      continue;
    }
    let custom: string | undefined;
    let valid = attribute.name === "test";
    if (text[cursor] === "(") {
      const end = skipArguments(text, cursor);
      let argumentCursor = skipTrivia(text, cursor + 1);
      // Empty lists and a trailing comma are accepted by the compiler parser.
      if (valid && text[argumentCursor] !== ")") {
        const argument = readIdent(text, argumentCursor);
        argumentCursor = skipTrivia(text, argument.end);
        valid = argument.name === "name" && text[argumentCursor] === "=";
        argumentCursor = skipTrivia(text, argumentCursor + 1);
        const literal = readStringLiteral(text, argumentCursor);
        custom = literal ? unescape(literal.value) : undefined;
        valid = valid && custom !== undefined && custom.length > 0;
        argumentCursor = skipTrivia(text, literal?.end ?? argumentCursor);
        if (text[argumentCursor] === ",") {
          argumentCursor = skipTrivia(text, argumentCursor + 1);
        }
      }
      valid = valid && text[argumentCursor] === ")" && argumentCursor === end - 1;
      cursor = skipTrivia(text, end);
    }
    if (valid && !test) {
      test = { custom };
    }
    while (groups > 0) {
      if (text[cursor] === ",") {
        cursor = skipTrivia(text, cursor + 1);
        if (text[cursor] === "@") {
          break;
        }
      }
      if (text[cursor] !== ")") {
        return { end: cursor };
      }
      groups--;
      cursor = skipTrivia(text, cursor + 1);
    }
  }
  return { end: cursor, test: groups === 0 ? test : undefined };
}

/**
 * The `@test` functions of a file, in source order. `moduleName` is the file
 * stem, the compiler's default display-name prefix.
 */
export function discoverNativeTests(text: string, moduleName: string): NativeTest[] {
  const tests: NativeTest[] = [];
  let index = 0;
  while (index < text.length) {
    const character = text[index];
    if (character === '"' || character === "'" || character === "`") {
      index = skipString(text, index);
      continue;
    }
    if (character === "/" && text[index + 1] === "/") {
      index = skipLineComment(text, index);
      continue;
    }
    if (character === "/" && text[index + 1] === "*") {
      index = skipBlockComment(text, index);
      continue;
    }
    if (character !== "@") {
      index++;
      continue;
    }
    const attributes = readAttributes(text, index);
    let cursor = attributes.end;
    if (!attributes.test) {
      index = Math.max(cursor, index + 1);
      continue;
    }
    // `trusted` is the only modifier a valid `@test` may carry.
    const modifier = readIdent(text, cursor);
    if (modifier.name === "trusted") {
      cursor = skipTrivia(text, modifier.end);
    }
    const keyword = readIdent(text, cursor);
    if (keyword.name !== "function") {
      index = Math.max(keyword.end, cursor + 1);
      continue;
    }
    const name = readIdent(text, skipTrivia(text, keyword.end));
    if (name.name.length === 0) {
      index = Math.max(name.end, keyword.end + 1);
      continue;
    }
    const position = positionAt(text, name.end - name.name.length);
    tests.push({
      name: name.name,
      display: attributes.test.custom ?? `${moduleName}::${name.name}`,
      line: position.line,
      character: position.character,
    });
    index = name.end;
  }
  return tests;
}
