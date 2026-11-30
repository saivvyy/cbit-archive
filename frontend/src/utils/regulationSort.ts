import type { IFilterOption } from '../components/Search/FilterDropdown';

/**
 * Sensibly sorts regulation options with newest/current regulations first.
 * Ensures "All Regulations" (empty value) is always the first item.
 * Regulations with numeric years (e.g. R25, R22, R22A, R20, R18) sort
 * descending by numeric year, with base regulations appearing before revisions (R22 before R22A).
 * Non-standard regulations sort alphabetically at the end.
 */
export function sortRegulations(options: IFilterOption[]): IFilterOption[] {
  const allOption = options.find((o) => o.value === '');
  const rest = options.filter((o) => o.value !== '');

  const parseKey = (s: string) => {
    const trimmed = s.trim();
    const withoutR = /^r/i.test(trimmed) ? trimmed.slice(1) : trimmed;
    const match = withoutR.match(/^(\d+)(.*)$/);
    if (match) {
      return { num: parseInt(match[1], 10), suffix: match[2].toUpperCase() };
    }
    return { num: null, suffix: trimmed.toUpperCase() };
  };

  rest.sort((a, b) => {
    const keyA = parseKey(a.value);
    const keyB = parseKey(b.value);
    if (keyA.num !== null && keyB.num !== null) {
      if (keyA.num !== keyB.num) {
        return keyB.num - keyA.num; // Descending numeric year: R25 before R22 before R20
      }
      return keyA.suffix.localeCompare(keyB.suffix); // Base regulation first, then variants: R22 before R22A
    }
    if (keyA.num !== null) return -1;
    if (keyB.num !== null) return 1;
    return a.value.localeCompare(b.value);
  });

  return allOption ? [allOption, ...rest] : rest;
}
