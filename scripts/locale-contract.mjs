import { readdir, readFile } from "node:fs/promises";
import path from "node:path";

export const LOCALES_DIR = "src-gpui/crates/media_tagger_client/locales";
// The one list of interface languages, in the order the language setting shows them; the
// client crate checks `Language::ALL` against it.
export const LANGUAGES_FILE = "languages.json";
// "??" or "?" between two letters: the mark of a lost non-ASCII character.
const CORRUPTED_QUESTION_MARK = /\?\?|[\p{L}]\?[\p{L}]/u;
const PLACEHOLDER_PATTERN = /\{\{\s*[\w.]+\s*\}\}/g;

export async function loadAppLanguageCodes(rootDir = process.cwd()) {
  const languagesPath = path.join(LOCALES_DIR, LANGUAGES_FILE);
  const list = JSON.parse(await readFile(path.join(rootDir, languagesPath), "utf8"));
  const codes = Array.isArray(list?.languages) ? list.languages.map((entry) => entry?.code) : [];
  if (
    !Array.isArray(codes) ||
    codes.length === 0 ||
    codes.some((code) => typeof code !== "string") ||
    new Set(codes).size !== codes.length ||
    codes[0] !== "en"
  ) {
    throw new Error(
      `${languagesPath}: languages must be a non-empty list of unique codes starting with en`
    );
  }
  return codes;
}

export async function readLocale(code, rootDir = process.cwd()) {
  const localePath = path.join(rootDir, LOCALES_DIR, `${code}.json`);
  return JSON.parse(await readFile(localePath, "utf8"));
}

function nodeType(value) {
  if (Array.isArray(value)) return "array";
  if (value === null) return "null";
  return typeof value;
}

function flatten(value, currentPath = "", output = new Map()) {
  const type = nodeType(value);
  if (type === "array") {
    value.forEach((entry, index) => {
      flatten(entry, `${currentPath}[${index}]`, output);
    });
  } else if (type === "object") {
    for (const [key, entry] of Object.entries(value)) {
      flatten(entry, currentPath ? `${currentPath}.${key}` : key, output);
    }
  } else {
    output.set(currentPath, { type, value });
  }
  return output;
}

function placeholders(value) {
  return typeof value === "string"
    ? [...value.matchAll(PLACEHOLDER_PATTERN)].map(([token]) => token).sort()
    : [];
}

export function validateLocaleTree(canonical, locale, code) {
  const errors = [];
  const expected = flatten(canonical);
  const actual = flatten(locale);

  for (const [key, expectedLeaf] of expected) {
    const actualLeaf = actual.get(key);
    if (!actualLeaf) {
      errors.push(`${code}: missing ${key}`);
      continue;
    }
    if (actualLeaf.type !== expectedLeaf.type) {
      errors.push(`${code}: ${key} has type ${actualLeaf.type}, expected ${expectedLeaf.type}`);
      continue;
    }
    const expectedPlaceholders = placeholders(expectedLeaf.value);
    const actualPlaceholders = placeholders(actualLeaf.value);
    if (JSON.stringify(actualPlaceholders) !== JSON.stringify(expectedPlaceholders)) {
      errors.push(
        `${code}: ${key} placeholders ${JSON.stringify(actualPlaceholders)}, expected ${JSON.stringify(expectedPlaceholders)}`
      );
    }
  }

  if (code !== "en") {
    for (const [key, leaf] of actual) {
      const expectedLeaf = expected.get(key);
      if (
        typeof leaf.value === "string" &&
        typeof expectedLeaf?.value === "string" &&
        !expectedLeaf.value.includes("?") &&
        CORRUPTED_QUESTION_MARK.test(leaf.value)
      ) {
        errors.push(`${code}: ${key} has a literal "?" inside a word (lost non-ASCII character)`);
      }
    }
  }

  for (const key of actual.keys()) {
    if (!expected.has(key)) errors.push(`${code}: extra ${key}`);
  }
  return errors;
}

export async function validateAllLocales(rootDir = process.cwd()) {
  const codes = await loadAppLanguageCodes(rootDir);
  const localeDir = path.join(rootDir, LOCALES_DIR);
  const files = (await readdir(localeDir))
    .filter((file) => file.endsWith(".json") && file !== LANGUAGES_FILE)
    .sort();
  const expectedFiles = codes.map((code) => `${code}.json`).sort();
  const errors = [];

  if (JSON.stringify(files) !== JSON.stringify(expectedFiles)) {
    errors.push(`locale files ${JSON.stringify(files)}, expected ${JSON.stringify(expectedFiles)}`);
  }

  const canonical = await readLocale("en", rootDir);
  for (const code of codes) {
    const locale = await readLocale(code, rootDir);
    errors.push(...validateLocaleTree(canonical, locale, code));
  }
  return { codes, errors };
}
