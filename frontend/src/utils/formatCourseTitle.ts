/**
 * Utility for formatting course titles consistently across the CBIT Archive.
 *
 * Requirements:
 * - Consistent Title Case display format.
 * - Capitalize the first and last word.
 * - Capitalize major words.
 * - Keep common minor words lowercase when they occur in the middle of a title:
 *   and, or, for, of, in, to, with, a, an, the, on, at, by, from
 * - Capitalize minor words when they are the first or last word.
 * - Preserve course codes exactly as they are.
 * - Preserve acronyms and technical abbreviations correctly (e.g. AI, NLP, CFD, EEE, ECE, CSE, IT, VLSI, CAD, DBMS, etc.).
 * - Avoid incorrectly capitalizing abbreviations (e.g. AI must not become Ai, IoT must not become Iot).
 * - Preserve Roman numerals (I, II, III, IV, etc.).
 * - For display only; does not rewrite database records or affect search queries.
 */

const MINOR_WORDS = new Set([
  'and',
  'or',
  'for',
  'of',
  'in',
  'to',
  'with',
  'a',
  'an',
  'the',
  'on',
  'at',
  'by',
  'from',
]);

const ACRONYMS = new Set([
  'AI',
  'ML',
  'NLP',
  'CFD',
  'EEE',
  'ECE',
  'CSE',
  'IT',
  'AIDS',
  'CSM',
  'CET',
  'VLSI',
  'CAD',
  'CAM',
  'CAE',
  'DBMS',
  'RDBMS',
  'SQL',
  'OS',
  'DLCA',
  'COA',
  'DLD',
  'DSP',
  'OOP',
  'OOPS',
  'API',
  'APIS',
  'UI',
  'UX',
  'AWS',
  'GCP',
  'PCB',
  'FEM',
  'FEA',
  'HVAC',
  'BEE',
  'EV',
  'IC',
  'DC',
  'AC',
  'RF',
  'HTML',
  'CSS',
  'XML',
  'JSON',
  'UG',
  'PG',
  'CBIT',
  'OU',
  'JNTU',
  'GATE',
  'GRE',
  'IOT',
]);

const SPECIAL_CASES: Record<string, string> = {
  iot: 'IoT',
  nosql: 'NoSQL',
  devops: 'DevOps',
  'ui/ux': 'UI/UX',
  'ai&ml': 'AI&ML',
  'ai&ds': 'AI&DS',
  'ai/ml': 'AI/ML',
  'c++': 'C++',
  'c#': 'C#',
};

const ROMAN_NUMERAL_REGEX = /^(?:X|IX|VIII|VII|VI|V|IV|III|II|I)$/i;
const COURSE_CODE_REGEX = /^[0-9]{2}[A-Z]{2,4}[0-9]{2,3}[A-Z]?$/i;

function formatSingleToken(
  raw: string,
  isFirst: boolean,
  isLast: boolean,
  isAfterColon: boolean
): string {
  // Extract leading/trailing punctuation (like parentheses, quotes, brackets)
  const match = raw.match(/^([^a-zA-Z0-9]*)(.*?)([^a-zA-Z0-9]*)$/);
  if (!match) return raw;

  const [, prefix, core, suffix] = match;
  if (!core) return raw;

  const lowerCore = core.toLowerCase();
  const upperCore = core.toUpperCase();

  // 1. Special cases (e.g. IoT, NoSQL)
  if (SPECIAL_CASES[lowerCore]) {
    return prefix + SPECIAL_CASES[lowerCore] + suffix;
  }

  // 2. Roman numerals (I, II, III, IV, etc.)
  if (ROMAN_NUMERAL_REGEX.test(core)) {
    return prefix + upperCore + suffix;
  }

  // 3. Course codes (e.g. 22ITC05N, 20CSC01)
  if (COURSE_CODE_REGEX.test(core)) {
    return prefix + upperCore + suffix;
  }

  // 4. Known acronyms
  if (ACRONYMS.has(upperCore)) {
    return prefix + upperCore + suffix;
  }

  // 5. Minor words: lowercase only when not first, not last, and not after colon
  if (MINOR_WORDS.has(lowerCore)) {
    if (!isFirst && !isLast && !isAfterColon) {
      return prefix + lowerCore + suffix;
    }
    // If first, last, or after colon: capitalize it
    return prefix + lowerCore.charAt(0).toUpperCase() + lowerCore.slice(1) + suffix;
  }

  // 6. Default word capitalization: First char uppercase, remaining lowercase
  const capitalized = core.charAt(0).toUpperCase() + core.slice(1).toLowerCase();
  return prefix + capitalized + suffix;
}

export function formatCourseTitle(title: string | null | undefined): string {
  if (!title || typeof title !== 'string') return '';
  const trimmed = title.trim();
  if (!trimmed) return '';

  const tokens = trimmed.split(/\s+/);
  const wordIndices: number[] = [];
  for (let i = 0; i < tokens.length; i++) {
    if (/[a-zA-Z0-9]/.test(tokens[i])) {
      wordIndices.push(i);
    }
  }

  if (wordIndices.length === 0) return trimmed;

  const firstWordIdx = wordIndices[0];
  const lastWordIdx = wordIndices[wordIndices.length - 1];

  let prevTokenEndedWithColon = false;

  const formattedTokens = tokens.map((token, i) => {
    // If token has no alphanumeric characters (e.g. '-', '&', '/'), preserve as-is
    if (!/[a-zA-Z0-9]/.test(token)) {
      prevTokenEndedWithColon = token.endsWith(':');
      return token;
    }

    const isFirst = i === firstWordIdx;
    const isLast = i === lastWordIdx;
    const isAfterColon = prevTokenEndedWithColon;

    let result: string;
    // Handle hyphenated compound words like "Object-Oriented"
    if (
      token.includes('-') &&
      !ROMAN_NUMERAL_REGEX.test(token) &&
      !COURSE_CODE_REGEX.test(token)
    ) {
      const parts = token.split('-');
      result = parts
        .map((part, pIdx) => {
          const isPartFirst = isFirst && pIdx === 0;
          const isPartLast = isLast && pIdx === parts.length - 1;
          return formatSingleToken(
            part,
            isPartFirst,
            isPartLast,
            isAfterColon && pIdx === 0
          );
        })
        .join('-');
    } else {
      result = formatSingleToken(token, isFirst, isLast, isAfterColon);
    }

    prevTokenEndedWithColon = token.endsWith(':');
    return result;
  });

  return formattedTokens.join(' ');
}
