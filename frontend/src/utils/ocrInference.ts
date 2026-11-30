import type { Exam, Semester } from "../types/question_paper.ts";

export interface IExtractedDetails {
    course_code: string | null;
    course_name: string | null;
    year: number | null;
    exam: Exam | null;
    semester: Semester | null;
    branch: string | null;
    regulation: string | null;
    academic_year: string | null;
    note: string | null;
    session: string | null;
    exam_set: string | null;
    variant: string | null;
}

const ROMAN_TO_NUM: Record<string, string> = {
    'i': '1', 'ii': '2', 'iii': '3', 'iv': '4',
    'v': '5', 'vi': '6', 'vii': '7', 'viii': '8'
};

const GENERIC_FILENAME_WORDS = new Set([
    'document', 'documents', 'doc', 'docs',
    'scan', 'scans', 'scanned', 'scanner', 'camscanner', 'adobescan', 'adobe scan', 'turboscan', 'genius scan',
    'file', 'files',
    'download', 'downloads',
    'untitled',
    'image', 'images', 'img',
    'photo', 'photos', 'pic', 'picture', 'pictures',
    'snapshot', 'screenshot', 'capture',
    'pdf',
    'output', 'out',
    'test', 'testfile', 'sample', 'example',
    'temp', 'tmp',
    'new doc', 'new document',
    'paper', 'papers', 'qp', 'question paper', 'questionpaper',
    'unknown', 'unknown course', 'unknown subject'
]);

/**
 * Detects whether a filename is a UUID, random hexadecimal/hash, device scan,
 * generic label (e.g. document.pdf, scan.pdf), or contains no meaningful course info.
 */
export function isMeaninglessFilename(filename: string | null | undefined): boolean {
    if (!filename || typeof filename !== 'string') return true;
    const base = filename.trim().replace(/\.pdf$/i, '').trim();
    if (!base) return true;

    // 1. UUID / GUID variations (e.g. fd9829f-2b1e-4400-8585-29fe40e39938 or standard 8-4-4-4-12)
    if (/^[0-9a-f]{6,12}(?:-[0-9a-f]{3,16}){3,6}$/i.test(base)) return true;

    // 2. Hexadecimal hashes (e.g. MD5, SHA-1, SHA-256, 12+ consecutive hex chars without words)
    if (/^[0-9a-fA-F]{12,}$/.test(base)) return true;

    // 3. Camera / scanner auto-generated device prefixes (IMG_..., PXL_..., DSC_..., WP_...)
    if (/^(?:IMG|PXL|DSC|WP|VID|AUD)[-_ ]?\d+/i.test(base)) return true;

    // 4. Pure numbers, dates, timestamps, or punctuation symbols (e.g. 160121733001, 20261122_153022)
    if (/^[\d\s_\-\.\(\)\[\]#]+$/.test(base)) return true;

    // 5. Generic names with optional trailing numbers/copies (e.g. document (1), scan_001)
    const normalized = base
        .replace(/[_\-]+/g, ' ')
        .replace(/\s+/g, ' ')
        .toLowerCase()
        .trim();

    const withoutTrailingNums = normalized.replace(/[\s\(\[]*\d+[\s\)\]]*$/g, '').trim();
    if (GENERIC_FILENAME_WORDS.has(normalized) || GENERIC_FILENAME_WORDS.has(withoutTrailingNums)) {
        return true;
    }

    const words = withoutTrailingNums.split(/\s+/).filter(Boolean);
    if (words.length > 0 && words.every(w => GENERIC_FILENAME_WORDS.has(w))) {
        return true;
    }

    // 6. Check if filename contains a valid CBIT course code (e.g. 22ITC01N, 20CSC01)
    const hasCourseCode = /\b[0-9]{2}\s*[A-Z]{2,5}\s*[0-9]{2,4}[A-Z]?\b/i.test(normalized);
    if (hasCourseCode) return false;

    // 7. Check if filename contains explicit regulation or exam category
    const hasRegulation = /\b(r[-–]?\s*\d{2}[a-z0-9]*)\b/i.test(normalized);
    const hasExam = /\b(mid\s*[12]|ct\s*[12]|class\s*test\s*[12ivx]*|see|endsem|supplementary|supply)\b/i.test(normalized);
    if (hasRegulation || hasExam) return false;

    // 8. Strip common metadata tokens (regulation, semester, exam, year, solutions) and check remaining content
    const remaining = normalized
        .replace(/\b(r(?:13|16|18|20|22|23|24|25|\d{2})[a-z]?)\b/g, '')
        .replace(/\b(sem(?:ester)?\s*[1-8ivx]+)\b/g, '')
        .replace(/\b(mid\s*[12]|ct\s*[12]|class\s*test\s*[12ivx]*|see|endsem|supplementary|supply)\b/g, '')
        .replace(/\b(20\d{2})\b/g, '')
        .replace(/\b(qp|question\s*paper|solutions?|with\s*solutions?|answers?|cbit)\b/g, '')
        .replace(/\s+/g, ' ')
        .trim();

    const letters = (remaining.match(/[a-z]/g) || []).length;
    if (letters < 3) return true;
    if (GENERIC_FILENAME_WORDS.has(remaining)) return true;

    return false;
}

/**
 * Validates whether a candidate string is a plausible course title.
 * Rejects UUIDs, random hashes, generic words, "Unknown Course", etc.
 */
export function isValidCourseNameCandidate(candidate: string | null | undefined): candidate is string {
    if (!candidate || typeof candidate !== 'string') return false;
    const trimmed = candidate.trim();
    if (trimmed.length < 3 || trimmed.length > 100) return false;

    const lower = trimmed.toLowerCase();
    if (
        lower === 'unknown course' ||
        lower === 'unknown' ||
        lower === 'unknown subject' ||
        lower === 'untitled question paper' ||
        lower === 'no course title' ||
        lower === 'no code' ||
        lower === 'new'
    ) {
        return false;
    }

    // Reject UUIDs with hyphens or spaces
    if (/[0-9a-f]{6,12}(?:-[0-9a-f]{3,16}){3,6}/i.test(trimmed)) return false;
    if (/^[0-9a-f]{6,12}(?:\s+[0-9a-f]{3,16}){3,6}$/i.test(trimmed)) return false;

    // Reject long hex hashes
    if (/^[0-9a-fA-F]{12,}$/.test(trimmed)) return false;

    // Reject camera / device prefixes
    if (/^(?:IMG|PXL|DSC|WP|VID|AUD)[-_ ]?\d+/i.test(trimmed)) return false;

    // Reject pure numbers or symbols
    if (/^[\d\s_\-\.\(\)\[\]#]+$/.test(trimmed)) return false;

    // Reject generic names
    const normalized = lower.replace(/[_\-]+/g, ' ').replace(/\s+/g, ' ').trim();
    const withoutTrailingNums = normalized.replace(/[\s\(\[]*\d+[\s\)\]]*$/g, '').trim();
    if (GENERIC_FILENAME_WORDS.has(normalized) || GENERIC_FILENAME_WORDS.has(withoutTrailingNums)) {
        return false;
    }

    // Must have at least 3 alphabetic letters
    const letters = (trimmed.match(/[a-zA-Z]/g) || []).length;
    if (letters < 3) return false;

    // Discard candidates containing code markers e.g. "Code No", "Course Code", "Sub Code", or ending in "Code"
    if (/\b(?:code\s*no\.?|course\s*code|sub(?:ject)?\s*code|paper\s*code)\b/i.test(trimmed) || /\bcode\b/i.test(trimmed)) {
        return false;
    }

    // Discard candidates containing header / administrative terms
    if (/\b(?:chaitanya|bharathi|cbit|autonomous|institute\s*of\s*technology|gandipet|hyderabad)\b/i.test(trimmed)) {
        return false;
    }
    if (/\b(?:examination|examinations|semester\s*end|\bsee\b|mid\s*sem|cie\b|class\s*test)\b/i.test(trimmed)) {
        return false;
    }
    if (/\b(?:max\.?\s*marks|duration|hours)\b/i.test(trimmed)) {
        return false;
    }
    if (/\b(?:answer\s*all|note\s*:|part\s*[-–]\s*[a-z]|section\s*[-–]\s*[a-z]|h\.?\s*t\.?\s*no|hall\s*ticket)\b/i.test(trimmed)) {
        return false;
    }
    if (/\b(?:regulation|reg\.?)\b/i.test(trimmed)) {
        return false;
    }

    // Discard hex-heavy words without vowels (random character hashes)
    const words = normalized.split(/\s+/);
    const wordsWithoutVowels = words.filter(
        (w) => /^[0-9a-f]+$/.test(w) && !/[aeiou]/.test(w)
    );
    if (words.length > 2 && wordsWithoutVowels.length / words.length > 0.5) {
        return false;
    }

    // Discard tokens with mixed letters and numbers (e.g. 'g2inlerzs', '22Inlr2s', '22CHE20')
    const mixedAlphanumeric = words.some(w => /^[a-z]+\d+|\d+[a-z]+/i.test(w) && !/^(?:sem\d+|r\d+|m\d+)$/i.test(w));
    if (mixedAlphanumeric) {
        return false;
    }

    return true;
}

/**
 * Normalizes course codes to correct OCR character confusion
 * (e.g. OCR scanning 'O'/'o' instead of '0', 'I'/'l' instead of '1', 'S'/'s' instead of '5', 'B'/'b' instead of '8' in numeric course portions)
 * e.g., 22ITCOIN -> 22ITC01N, 20CSC01 -> 20CSC01, 22ITC01N -> 22ITC01N, 22ITCOSN -> 22ITC05N
 */
export function normalizeCourseCode(rawCode: string): string {
    const code = rawCode.trim().toUpperCase().replace(/[\s-]/g, '');
    const cbitMatch = code.match(/^(\d{2})([A-Z]{2,5})([0-9OIlSsBb]{2,4})([A-Z]{0,2})$/i);
    if (cbitMatch) {
        const [_, year, dept, numPart, suffix] = cbitMatch;
        const fixedNum = numPart
            .replace(/[Oo]/g, '0')
            .replace(/[Il]/g, '1')
            .replace(/[Ss]/g, '5')
            .replace(/[Bb]/g, '8');
        return `${year}${dept.toUpperCase()}${fixedNum}${suffix.toUpperCase()}`;
    }
    return code;
}

export function reconstructTextFromContent(items: any[]): string {
    if (!items || items.length === 0) return '';
    const lineTolerance = 4;
    const lines: any[][] = [];
    let currentLine: any[] = [];
    let currentY: number | null = null;

    for (const item of items) {
        if (!item.str && !item.hasEOL) continue;
        const x = item.transform ? item.transform[4] : 0;
        const y = item.transform ? item.transform[5] : 0;
        const w = item.width || 0;

        if (currentY === null) {
            currentY = y;
            if (item.str) currentLine.push({ str: item.str, x, y, w });
            if (item.hasEOL) {
                lines.push(currentLine);
                currentLine = [];
                currentY = null;
            }
        } else if (Math.abs(y - currentY) > lineTolerance) {
            if (currentLine.length > 0) {
                lines.push(currentLine);
            }
            currentLine = [];
            currentY = y;
            if (item.str) currentLine.push({ str: item.str, x, y, w });
            if (item.hasEOL) {
                lines.push(currentLine);
                currentLine = [];
                currentY = null;
            }
        } else {
            if (item.str) currentLine.push({ str: item.str, x, y, w });
            if (item.hasEOL) {
                lines.push(currentLine);
                currentLine = [];
                currentY = null;
            }
        }
    }
    if (currentLine.length > 0) {
        lines.push(currentLine);
    }

    const lineStrings = lines.map(line => {
        line.sort((a, b) => a.x - b.x);
        let lineStr = '';
        let lastEnd: number | null = null;
        for (const item of line) {
            if (!item.str) continue;
            if (lastEnd === null) {
                lineStr += item.str;
            } else {
                const gap = item.x - lastEnd;
                if (gap >= 2.5 && !lineStr.endsWith(' ') && !item.str.startsWith(' ')) {
                    lineStr += ' ';
                }
                lineStr += item.str;
            }
            lastEnd = item.x + item.w;
        }
        return lineStr.trim();
    }).filter(Boolean);

    return lineStrings.join('\n');
}

export function cleanTitleCandidate(candidate: string | null | undefined): string | null {
    if (!candidate) return null;
    let c = candidate.trim()
        .replace(/^[\(\[\{<]+|[\)\]\}>]+$/g, '')
        .replace(/^[-–:;\s]+|[-–:;\s]+$/g, '')
        .trim();
    
    // Strip leading "Subject:", "Course Name:", "Paper:", etc.
    c = c.replace(/^(?:subject|course|paper)(?:\s*name|\s*title)?\s*[:\-\s]*/i, '').trim();

    // Strip trailing parenthesized course codes e.g. (22ITC01N), (22ITCO1N)
    c = c.replace(/[\(\[]\s*[0-9A-Za-z\s]{5,12}\s*[\)\]]/g, '').trim();

    // Noise checks:
    // If it contains pipes '|' or has fewer than 4 letters or has a 4-digit year, it's not a title
    if (c.includes('|') || /\b20\d{2}\b/.test(c)) return null;
    
    const letterCount = (c.match(/[a-zA-Z]/g) || []).length;
    if (letterCount < 4 || letterCount / c.length < 0.45) return null;

    // Reject single nonsensical unspaced tokens with erratic internal capitalization (e.g. DODOAGEEanAE)
    if (!c.includes(' ') && /[a-z]+[A-Z]+[a-z]+/.test(c)) return null;
    
    const excludedPatterns = [
        /\b(?:chaitanya|cbit|institute of technology|autonomous|gandipet|hyderabad)\b/i,
        /^(?:b\.?e\.?|b\.?tech|m\.?tech|mca|mba)\b/i,
        /^(?:common\s*to|\(common)/i,
        /\b(?:examination|examinations|semester\s*end|\bsee\b|mid\s*sem|cie\s*[-–]?\s*\d|class\s*test)\b/i,
        /^date\s*:|^time\s*:|max\.?\s*marks|duration|hours\b/i,
        /^answer\s*all|^note\s*:|^part\s*[-–]|^section\s*[-–]|h\.?\s*t\.?\s*no/i,
        /^\d+\s*[\.\)]/,
        /^(?:r[-–]?\d{2}[a-z0-9]*|sem(?:ester)?\s*[:\-]?\s*[1-8ivx]+)$/i,
        /\b(?:code\s*no\.?|course\s*code|sub(?:ject)?\s*code|paper\s*code)\b/i,
        /\b(?:regulation|reg\.?)\b/i,
        /\b(?:branch(?:es)?|department(?:s)?)\s*:/i,
        /^prepared\s*by/i,
    ];
    
    for (const pat of excludedPatterns) {
        if (pat.test(c)) return null;
    }
    
    if (!isValidCourseNameCandidate(c)) return null;
    if (c.length < 3 || c.length > 80) return null;
    return c;
}

export function extractCourseTitle(lines: string[], courseCode: string | null): string | null {
    const headerLines = lines.slice(0, 16);

    // Strategy 0: Explicit subject/course/paper header lines: e.g. "SUBJECT: DIGITAL LOGIC AND COMPUTER ARCHITECTURE (22ITCO1N)"
    for (const line of headerLines) {
        if (/^(?:subject|course|paper)(?:\s*name|\s*title)?\s*[:\-\s]+/i.test(line)) {
            let stripped = line.replace(/^(?:subject|course|paper)(?:\s*name|\s*title)?\s*[:\-\s]*/i, '');
            stripped = stripped.replace(/[\(\[]\s*[0-9A-Za-z\s]{5,12}\s*[\)\]]/g, '').trim();
            const cleaned = cleanTitleCandidate(stripped);
            if (cleaned) {
                return cleaned;
            }
        }
    }
    
    // Strategy 1: Title on same line as course code: e.g. "DISCRETE MATHEMATICS (22ITC05N)"
    // Skip code declaration lines such as "Code No.: 22CHE20" or "Sub Code: 20CSC01"
    if (courseCode) {
        const codePattern = courseCode.replace(/0/g, '[0O]').replace(/1/g, '[1I]');
        const codeRegex = new RegExp(`[\\(\\[\\-:–]?\\s*${codePattern}\\s*[\\)\\]]?`, 'gi');
        for (let i = 0; i < headerLines.length; i++) {
            const line = headerLines[i];
            if (/\b(?:code\s*no\.?|course\s*code|sub(?:ject)?\s*code|paper\s*code)\b/i.test(line)) {
                continue;
            }
            if (new RegExp(codePattern, 'i').test(line)) {
                const stripped = line.replace(codeRegex, '');
                const cleaned = cleanTitleCandidate(stripped);
                if (cleaned) {
                    return cleaned;
                }
            }
        }
    }
    
    // Strategy 2: Title below examination line (very common in CBIT Main / SEE / Mid papers)
    let examLineIdx = -1;
    for (let i = 0; i < headerLines.length; i++) {
        if (/examination|exam\b|class\s*test/i.test(headerLines[i]) && !/code|part|answer|note/i.test(headerLines[i])) {
            examLineIdx = i;
            break;
        }
    }
    if (examLineIdx >= 0) {
        for (let i = examLineIdx + 1; i < Math.min(headerLines.length, examLineIdx + 5); i++) {
            const cleaned = cleanTitleCandidate(headerLines[i]);
            if (cleaned) {
                return cleaned;
            }
        }
    }
    
    // Strategy 3: Title on line immediately before or after standalone course code
    if (courseCode) {
        for (let i = 0; i < headerLines.length; i++) {
            if (headerLines[i].toUpperCase().includes(courseCode.toUpperCase())) {
                if (i > 0) {
                    const prevCleaned = cleanTitleCandidate(headerLines[i - 1]);
                    if (prevCleaned) return prevCleaned;
                }
                if (i + 1 < headerLines.length) {
                    const nextCleaned = cleanTitleCandidate(headerLines[i + 1]);
                    if (nextCleaned) return nextCleaned;
                }
            }
        }
    }
    
    // Strategy 4: General scan of remaining header lines
    for (const line of headerLines) {
        const cleaned = cleanTitleCandidate(line);
        if (cleaned) {
            return cleaned;
        }
    }
    
    return null;
}

export function extractRegulationFromHeader(headerText: string, fullText?: string): string | null {
    const cleanCandidate = (rawVal: string, isExplicitLabel: boolean = false): string | null => {
        if (!rawVal) return null;
        let s = rawVal.trim().toUpperCase()
            .replace(/^[\[\(\{"']+|[\]\)\}"']+$/g, '')
            .replace(/\s+/g, ' ')
            .trim();

        // If it starts with R followed by hyphen, dot, space, e.g. "R-22", "R.22", "R 22", "R-22A"
        const rMatch = s.match(/^R\s*[-–.]?\s*(\d{2}[A-Z0-9]*)$/i);
        if (rMatch) {
            return `R${rMatch[1].toUpperCase()}`;
        }

        // If it is 4-digit regulation year, e.g. "2022", "2020", "2018", "2016", "2013", "2025"
        // Under CBIT / Indian autonomy, Regulation 2022 is canonicalized as R22
        const yearMatch = s.match(/^(?:20)?(\d{2})$/);
        if (yearMatch) {
            return `R${yearMatch[1]}`;
        }

        // OCR character confusion repairs (when in explicit regulation context or bracketed)
        // B22 / P22 / E22 -> R22
        const bpeMatch = s.match(/^[BPE]\s*[-–.]?\s*(\d{2}[A-Z0-9]*)$/i);
        if (bpeMatch && isExplicitLabel) {
            return `R${bpeMatch[1].toUpperCase()}`;
        }
        // R2Z -> R22
        const r2zMatch = s.match(/^R(\d)[Zz]$/);
        if (r2zMatch) {
            return `R${r2zMatch[1]}2`;
        }
        // R2O -> R20
        const r2oMatch = s.match(/^R(\d)[Oo]$/);
        if (r2oMatch) {
            return `R${r2oMatch[1]}0`;
        }
        // RI8 -> R18, RI6 -> R16, RI3 -> R13
        const riMatch = s.match(/^R[I1l](\d)$/i);
        if (riMatch) {
            return `R1${riMatch[1]}`;
        }
        if (s === 'R1B') {
            return 'R18';
        }

        // If explicit label provided custom regulation name (e.g. AUTONOMOUS-2024, CBCS-2021, etc.)
        // Ensure it doesn't match standard course code pattern (e.g. 20CSC01, 22ITC01N)
        if (isExplicitLabel && /^[A-Z0-9_\-]{2,20}$/.test(s) && !/^\d{2}[A-Z]{2,5}\d{2}/.test(s)) {
            return s;
        }

        return null;
    };

    const searchScope = [headerText];
    if (fullText && fullText !== headerText) {
        const topLines = fullText.split('\n').slice(0, 30).join('\n');
        if (topLines.length > headerText.length) {
            searchScope.push(topLines);
        }
    }

    for (const text of searchScope) {
        // 1. Explicit labeled regulation: "Regulation: R22", "Reg. R-22", "Regulations: 2022", "Under Regulation R22"
        const explicitMatch = text.match(/(?:regulation|regulations|reg\.?|scheme\s*of\s*instruction\s*(?:&|and)\s*examination)\s*[:\-–=.]+\s*([A-Za-z0-9_\-\.]{2,20})/i) ||
                             text.match(/(?:regulation|regulations)\s+([A-Za-z0-9_\-\.]{2,20})/i);
        if (explicitMatch) {
            const cleaned = cleanCandidate(explicitMatch[1], true);
            if (cleaned) return cleaned;
        }

        // 1b. Postfix labeled: "R22 Regulations", "2022 Regulations", "R-20 Regulation" (single line only, not followed by colon)
        const postfixMatch = text.match(/\b(R\s*[-–.]?\s*\d{2}[A-Z0-9]*|20\d{2}|\d{2})[ \t]+(?:regulations?|regulation)\b(?!\s*[:\-–=.])/i);
        if (postfixMatch) {
            const cleaned = cleanCandidate(postfixMatch[1], true);
            if (cleaned) return cleaned;
        }

        // 2. Boxed or bracketed regulation: "[ R22 ]", "[ R-22 ]", "[ R 22A ]", "( R20 )", "[ 2022 ]", "[ B22 ]", "[ P22 ]"
        const bracketedMatch = text.match(/\[\s*([A-Za-z0-9_\-\.\s]{2,10})\s*\]|\(\s*(R\s*[-–.]?\s*\d{2}[A-Za-z0-9]*|[BPE]\s*[-–.]?\s*\d{2}[A-Za-z0-9]*)\s*\)/i);
        if (bracketedMatch) {
            const rawVal = bracketedMatch[1] || bracketedMatch[2];
            const cleaned = cleanCandidate(rawVal, true);
            if (cleaned && /^R\d{2}[A-Z0-9]*$/.test(cleaned)) {
                return cleaned;
            }
        }

        // 3. Standalone regulation token: "R22", "R-22", "R 20", "R22A", "R-18", "R16", "R13"
        // Must be surrounded by non-alphanumeric boundaries
        const standaloneMatch = text.match(/(?:^|[^a-zA-Z0-9])(R\s*[-–.]?\s*\d{2}[A-Za-z0-9]*)(?=[^a-zA-Z0-9]|$)/i);
        if (standaloneMatch) {
            const cleaned = cleanCandidate(standaloneMatch[1], false);
            if (cleaned && /^R\d{2}[A-Z0-9]*$/.test(cleaned)) {
                return cleaned;
            }
        }
    }

    return null;
}

export function extractYearFromHeader(
    headerText: string,
    fullText: string,
    academic_year: string | null,
    examType: Exam | null
): number | null {
    const isSupplementary =
        examType === 'supplementary' ||
        headerText.toLowerCase().includes('supplementary') ||
        headerText.toLowerCase().includes('backlog');

    const searchScope = [headerText];
    if (fullText && fullText !== headerText) {
        const topLines = fullText.split('\n').slice(0, 30).join('\n');
        if (topLines.length > headerText.length) {
            searchScope.push(topLines);
        }
    }

    const MONTHS = 'January|February|March|April|May|June|July|August|September|October|November|December|Jan|Feb|Mar|Apr|Jun|Jul|Aug|Sep|Oct|Nov|Dec';

    const parseTwoDigitYear = (yyStr: string): number | null => {
        const yy = parseInt(yyStr, 10);
        if (isNaN(yy)) return null;
        if (yy >= 10 && yy <= 35) return 2000 + yy;
        if (yy >= 70 && yy <= 99) return 1900 + yy;
        return null;
    };

    for (const text of searchScope) {
        // 1. Explicit examination markers: "Held in ...", "Conducted in ...", "Month & Year: ...", "Session: ..."
        const explicitHeldIn = text.match(
            /(?:held\s*in|conducted\s*in|month\s*(?:&|and)\s*year(?:\s*of\s*exam(?:ination)?)?|session|exam(?:ination)?\s*(?:year|held))\s*[:\-–\s]*(?:[A-Za-z]+(?:\s*[/–-]\s*[A-Za-z]+)?\s*[-–/,\s]*)?\b(20\d{2})\b/i
        );
        if (explicitHeldIn) {
            return Number(explicitHeldIn[1]);
        }

        const explicitHeldIn2Digit = text.match(
            new RegExp(`(?:held\\s*in|conducted\\s*in|month\\s*(?:&|and)\\s*year(?:\\s*of\\s*exam(?:ination)?)?)\\s*[:\\-–\\s]*(?:(?:${MONTHS})(?:\\s*[/–-]\\s*(?:${MONTHS}))?\\s*[-–/\\s]*)?\\b([2-3]\\d)\\b`, 'i')
        );
        if (explicitHeldIn2Digit) {
            const yr = parseTwoDigitYear(explicitHeldIn2Digit[1]);
            if (yr) return yr;
        }

        // 2. Explicit labeled exam date: "Date: 25.11.2024", "Exam Date: 12/11/25", "Date: 05-11-2026"
        const labeledDate = text.match(
            /(?:exam(?:ination)?\s*date|date\s*of\s*exam(?:ination)?|date)\s*[:\-–\s]*\b(\d{1,2})[\.\-–/](\d{1,2})[\.\-–/]((?:20\d{2})|\d{2})\b/i
        );
        if (labeledDate) {
            const yPart = labeledDate[3];
            if (yPart.length === 4) {
                return Number(yPart);
            } else {
                const yr = parseTwoDigitYear(yPart);
                if (yr) return yr;
            }
        }

        // 3. Month + Year in header: "November 2024", "Nov-2026", "Nov-25", "Nov 25", "May/June 2024", "MAY 2025"
        const month4DigitYear = text.match(
            new RegExp(`\\b(?:${MONTHS})(?:\\s*[/–-]\\s*(?:${MONTHS}))?\\s*[-–/,\\s]*(20\\d{2})\\b`, 'i')
        );
        if (month4DigitYear) {
            return Number(month4DigitYear[1]);
        }

        const month2DigitYear = text.match(
            new RegExp(`\\b(?:${MONTHS})(?:\\s*[/–-]\\s*(?:${MONTHS}))?\\s*[-–/\\s]+([2-3]\\d)(?!\\s*,\\s*\\d{4}|\\s+\\d{4})\\b`, 'i')
        );
        if (month2DigitYear) {
            const yr = parseTwoDigitYear(month2DigitYear[1]);
            if (yr) return yr;
        }

        // 4. Formatted calendar date in header: "25.11.2024", "15-09-2022", "12/11/2023"
        const calendarDate = text.match(/\b\d{1,2}[\.\-–/]\d{1,2}[\.\-–/](20\d{2})\b/i);
        if (calendarDate) {
            return Number(calendarDate[1]);
        }
    }

    // 5. Academic Year Range Disambiguation:
    // If academic year is "2024-2025" and exam was in November, year is 2024; if exam was in April, year is 2025.
    // When only academic year is present without month, leave null if ambiguous.
    // Never assume year for supplementary or backlog papers.
    if (academic_year && !isSupplementary) {
        const ayParts = academic_year.split('-');
        if (ayParts.length === 2) {
            const startYr = parseInt(ayParts[0], 10);
            const endYr = parseInt(ayParts[1], 10);
            if (!isNaN(startYr) && !isNaN(endYr)) {
                const monthMatch = headerText.match(new RegExp(`\\b(${MONTHS})\\b`, 'i'));
                if (monthMatch) {
                    const m = monthMatch[1].toLowerCase();
                    const firstHalfMonths = ['jul', 'july', 'aug', 'august', 'sep', 'september', 'oct', 'october', 'nov', 'november', 'dec', 'december'];
                    const secondHalfMonths = ['jan', 'january', 'feb', 'february', 'mar', 'march', 'apr', 'april', 'may', 'jun', 'june'];
                    if (firstHalfMonths.includes(m)) {
                        return startYr;
                    } else if (secondHalfMonths.includes(m)) {
                        return endYr;
                    }
                }
            }
        }
    }

    // 6. Standalone year fallback (only for regular exams with unambiguous isolated year)
    // Never assume year for supplementary or backlog papers without explicit date/month
    if (isSupplementary) {
        return null;
    }

    // Prepare text for standalone year search:
    // Strip academic year ranges (e.g. "2024-2025", "2024-25")
    // Strip regulation clauses (e.g. "Regulation: 2022", "2022 Regulations")
    let sanitizedForYear = headerText
        .replace(/(?:academic\s*year|ay)?\s*[:\-–\s]*\b(?:20\d{2})\s*[-–/]\s*(?:20\d{2}|\d{2})\b/gi, ' ')
        .replace(/(?:regulation|regulations|reg\.?)\s*[:\-–=.]*\s*(?:20\d{2}|\d{2})\b/gi, ' ')
        .replace(/\b(?:20\d{2})\s+regulations?\b/gi, ' ')
        .replace(/\b(?:time|hours?|hrs?)\s*[:\-–\s]*\d+/gi, ' ')
        .replace(/\b(?:max\.?\s*marks?|marks?)\s*[:\-–\s]*\d+/gi, ' ');

    const isolatedYearMatch = sanitizedForYear.match(/(?:^|[^\d-])(20\d{2})(?:[^\d-]|$)/);
    if (isolatedYearMatch) {
        const candidate = Number(isolatedYearMatch[1]);
        if (!academic_year || !academic_year.startsWith(candidate.toString())) {
            return candidate;
        }
    }

    return null;
}

export function extractDetailsFromText(text: string, isFilename: boolean = false): IExtractedDetails {
    if (isFilename && isMeaninglessFilename(text)) {
        return {
            course_code: null,
            course_name: null,
            year: null,
            exam: null,
            semester: null,
            branch: null,
            regulation: null,
            academic_year: null,
            note: null,
            session: null,
            exam_set: null,
            variant: null,
        };
    }

    const linesList = text.split('\n').map((l) => l.trim()).filter(Boolean);

    // Locate boundary where questions/instructions start so questions don't pollute metadata inference
    let headerEndIdx = linesList.length;
    for (let i = 0; i < linesList.length; i++) {
        const l = linesList[i];
        if (
            /^(?:part\s*[-–:]?\s*[a-z0-9]|section\s*[-–:]?\s*[a-z0-9]|group\s*[-–:]?\s*[a-z0-9]|note\s*:|instructions?\s*:|answer\s+all\b|answer\s+any\b)/i.test(l) ||
            /^(?:Q(?:uestion)?\.?\s*\d+|\(?\s*\d+\s*[\.\)]\s*(?:[A-Z]|Define|Explain|What|Describe|State|Prove|Calculate|Find|Show|Compare|Write|Discuss|Determine|Evaluate|Derive|Differentiate|List|Outline))/i.test(l)
        ) {
            headerEndIdx = i;
            break;
        }
    }
    const cleanHeaderLines = linesList.slice(0, Math.max(1, Math.min(headerEndIdx, 25)));
    const headerText = cleanHeaderLines.join('\n');

    // 1. Course Code: support CBIT formats (e.g. 22ITC01N, 20CSC01, 18EGC01), legacy (CS10001), and explicit markers
    let courseCode: string | null = null;

    // A. Explicit markers: "Code No.: 22ITCOIN", "Course Code: 20CSC01", "Sub Code: ..."
    const markerMatch = headerText.match(/(?:(?:course|sub(?:ject)?|paper)\s+code|code\s*(?:no\.?)?)[ \t]*[:\-[ \t]]*[\(\[]?[ \t]*([0-9A-Z][0-9A-Za-z \t]{3,10}[0-9A-Za-z])\b/i);
    if (markerMatch) {
        courseCode = normalizeCourseCode(markerMatch[1]);
    }

    // B. Parenthesized code: e.g. (22ITC05N)
    if (!courseCode) {
        const parenMatch = headerText.match(/\(\s*([0-9OIl]{2}\s*[A-Z]{2,5}\s*[0-9OIlSsBb]{2,4}\s*[A-Z]{0,2})\s*\)/i);
        if (parenMatch) {
            courseCode = normalizeCourseCode(parenMatch[1]);
        }
    }

    // C. Standard CBIT pattern: 2 digits + 2-5 letters + 2-4 digits + optional 1-2 letter suffix (e.g. 22ITC01N, 20CSC01)
    if (!courseCode) {
        const cbitCourseCode = headerText.match(/\b([0-9OIl]{2}\s*[A-Z]{2,5}\s*[0-9OIlSsBb]{2,4}\s*[A-Z]{0,2})\b/i);
        if (cbitCourseCode) {
            courseCode = normalizeCourseCode(cbitCourseCode[1]);
        }
    }

    // D. Legacy code pattern (e.g. CS10001)
    if (!courseCode) {
        const legacyCourseCode = headerText.match(/\b([A-Z]{2}\s*\d{5})\b/i);
        if (legacyCourseCode) {
            courseCode = legacyCourseCode[1].replace(/\s*/g, '').toUpperCase();
        }
    }

    // 2. Regulation: Extract explicit regulation printed on the paper
    // Preserves exact identifier as printed (e.g. R22, R22A, R20, R25, etc.) without hardcoded whitelist or collapsing variants
    const regulation = extractRegulationFromHeader(headerText, text);

    // 3. Exam category: Mid 1, Mid 2, SEE, Supplementary
    // Class Test 1 (CT1) is Mid 1. Class Test 2 (CT2) is Mid 2.
    // Check Mid 2 / Class Test 2 first to avoid Roman numeral prefix confusion (II vs I).
    // Prioritize explicit Supplementary/Supply over generic Backlog; CBIT "Main / Backlog" and
    // "Backlog Examination" headers map to SEE.
    let examType: Exam | null = null;
    if (headerText.match(/(?:class[\s_]*test[\s_]*[-–]?[\s_]*(?:2|ii\b|1i\b|i1\b|11\b)|c\.?t\.?[\s_]*[-–]?[\s_]*(?:2|ii\b|1i\b|i1\b|11\b)|mid(?:[-_]|\s*)?(?:sem(?:ester)?)?[\s_]*[-–]?[\s_]*(?:2|ii\b|1i\b|i1\b|11\b)|cie[\s_]*[-–]?[\s_]*(?:2|ii\b|1i\b|i1\b|11\b)|(?:2nd|ii|1i)[\s_]*[-–]?[\s_]*(?:mid|cie|class[\s_]*test|ct)\b|\bii[\s_]*[-–]?[\s_]*mid\b)/i)) {
        examType = 'mid2';
    } else if (headerText.match(/(?:class[\s_]*test[\s_]*[-–]?[\s_]*(?:1|i\b)|c\.?t\.?[\s_]*[-–]?[\s_]*(?:1|i\b)|mid(?:[-_]|\s*)?(?:sem(?:ester)?)?[\s_]*[-–]?[\s_]*(?:1|i\b)|cie[\s_]*[-–]?[\s_]*(?:1|i\b)|(?:1st|i)[\s_]*[-–]?[\s_]*(?:mid|cie|class[\s_]*test|ct)\b|\bi[\s_]*[-–]?[\s_]*mid\b)/i)) {
        examType = 'mid1';
    } else if (headerText.match(/\b(?:supplementary|supply|supple)\b/i)) {
        examType = 'supplementary';
    } else if (headerText.match(/(?:semester[\s_]*end(?:[\s_]*examinations?)?|\bsee\b|\(?\s*main\s*\)?[\s_]*(?:[\/&]\s*backlog)?[\s_]*(?:exam(?:ination)?|sem(?:ester)?)?|\bregular\b|\bbacklog\b|end[\s_]*sem(?:ester)?|(?:semester[\s_]*)?(?:\([^)]+\)[\s_]*)?end[\s_]*examinations?)/i)) {
        examType = 'see';
    }

    // 4. Semester: Semesters 1 to 8 (Arabic or Roman numerals, including common Tesseract Roman OCR confusions near Sem/Semester)
    // Remove "Mid Semester 1/2" and "Class Test 1/2" exam phrases first so they don't corrupt degree semester extraction
    const linesWithoutMidSem = headerText
        .replace(/mid(?:\s*|-)?sem(?:ester)?\s*[12]/gi, '')
        .replace(/class\s*test\s*[-–]?\s*[12ivx]+/gi, '')
        .replace(/\bct\s*[-–]?\s*[12ivx]+\b/gi, '');
    const normalizeOcrRomanSemester = (rawToken: string): string | null => {
        const repaired = rawToken
            .toLowerCase()
            .replace(/l/g, 'i')
            .replace(/1/g, 'i');
        return ROMAN_TO_NUM[rawToken.toLowerCase()] ?? ROMAN_TO_NUM[repaired] ?? (/^[1-8]$/.test(rawToken) ? rawToken : null);
    };
    let semester: Semester | null = null;
    const semMatch = linesWithoutMidSem.match(/(?:semester|sem\.?)\s*[-–:]?\s*([1-8]|v[i1l]{1,3}|[i1l]v|[i1l]{1,3})\b/i) ||
                     linesWithoutMidSem.match(/\b([1-8]|v[i1l]{1,3}|[i1l]v|[i1l]{1,3})\s*(?:st|nd|rd|th)?[-–\s]*sem(?:ester)?\b/i);
    if (semMatch) {
        const parsedSem = normalizeOcrRomanSemester(semMatch[1]);
        if (parsedSem) {
            semester = parsedSem as Semester;
        }
    } else {
        const legacySemMatch = linesWithoutMidSem.match(/[^\w]*(spring|autumn)[^\w]*/i);
        if (legacySemMatch) {
            semester = legacySemMatch[1].toLowerCase() as Semester;
        }
    }

    // 5. Branches (supports multi-branch papers, e.g. "Common to CET, IT & AI&DS" or "B.E. (IT, AI&DS and CSE(IoT & CSBCT)")
    let branch: string | null = null;
    const commonToMatch = headerText.match(/(?:common\s*to|branch(?:es)?|department(?:s)?)\s*[:\-\s]*([^\n\r]+)/i);
    const degreeLineMatch = headerText.match(/b\.?(?:e|tech)\.?\s*\(?([a-z\s&,\(\)\-]+)\)?(?:\s+[1-8ivx]+|\s+sem)/i);
    const branchCandidateText = commonToMatch
        ? commonToMatch[1]
        : degreeLineMatch
            ? degreeLineMatch[1]
            : cleanHeaderLines.slice(0, 8).join('\n');

    const branchMatches: { code: string; index: number }[] = [];

    const checkBranch = (regex: RegExp, code: string) => {
        const m = branchCandidateText.match(regex);
        if (m && m.index !== undefined) {
            branchMatches.push({ code, index: m.index });
        }
    };

    // Check specific sub-disciplines before generic parent branches:
    // CET: CSE(IoT & CSBCT), CSE-IOT, IOT, CSBCT, CET
    checkBranch(/cse\s*[\(\-]?\s*(?:iot|csbct|cyber)|csbct|\b(?:cet|iot|cs-iot|csiot)\b/i, 'CET');

    // CSM: CSE(AI&ML), CSE(AIML), AI&ML, AIML, CSM
    checkBranch(/cse\s*[\(\-]?\s*(?:ai|aiml|machine)|\b(?:csm|aiml|ai&ml|ai\s*&\s*ml)\b/i, 'CSM');

    // Standalone CSE (only if CSE is not merely part of CSE(IoT...) or CSE(AI...))
    const withoutSpecialCse = branchCandidateText
        .replace(/cse\s*(?:\([^)]*(?:iot|csbct|cyber)[^)]*\)|-\s*(?:iot|csbct|cyber))/gi, '')
        .replace(/cse\s*(?:\([^)]*(?:ai|aiml|machine)[^)]*\)|-\s*(?:ai|aiml))/gi, '');
    const cseMatch = withoutSpecialCse.match(/\bcse\b/i);
    if (cseMatch && cseMatch.index !== undefined) {
        const originalIndex = branchCandidateText.search(/\bcse\b/i);
        branchMatches.push({ code: 'CSE', index: originalIndex });
    }

    // IT department: match uppercase 'IT', 'I.T.', or 'Information Technology'
    // Do NOT match lowercase 'it'
    checkBranch(/\b(?:IT|I\.T\.|Information\s*Technology)\b/, 'IT');
    checkBranch(/\b(?:aids|ai\s*(?:&|and)\s*ds|ai-ds|ai_ds|artificial\s+intelligence\s*(?:&|and)\s*data\s*science)\b/i, 'AIDS');
    const hasBranchListContext =
        Boolean(commonToMatch || degreeLineMatch || /\b(?:b\.?\s*e\.?|b\.?\s*tech|chaitanya\s+bharathi|cbit|common\s+to)\b/i.test(headerText)) &&
        /\b(?:IT|CET|CSE|CSM|ECE|EEE|MECH|CIVIL|CHEM|BIOTECH)\b/i.test(branchCandidateText);
    if (hasBranchListContext) {
        checkBranch(/\bai\s*,\s*ds\b/i, 'AIDS');
        checkBranch(/\bdi\s*(?:,|&|and)\s*ds\b/i, 'AIDS');
    }
    checkBranch(/\bece\b/i, 'ECE');
    checkBranch(/\beee\b/i, 'EEE');
    checkBranch(/\b(?:mech|mechanical)\b/i, 'MECH');
    checkBranch(/\bcivil\b/i, 'CIVIL');
    checkBranch(/\b(?:chem|chemical)\b/i, 'CHEM');
    checkBranch(/\b(?:biotech|bio-tech|biotechnology)\b/i, 'BIOTECH');

    // If no branch was matched from text, but course code is known, map from course code department prefix
    const COURSE_CODE_BRANCH_MAP: Record<string, string> = {
        'CSC': 'CSE', 'CSE': 'CSE',
        'ITC': 'IT', 'IT': 'IT',
        'CHE': 'CHEM',
        'ECC': 'ECE', 'ECE': 'ECE',
        'EEC': 'EEE', 'EEE': 'EEE',
        'MEC': 'MECH', 'MED': 'MECH',
        'CEC': 'CIVIL', 'CIV': 'CIVIL',
        'BTC': 'BIOTECH', 'BIO': 'BIOTECH',
        'ADC': 'AIDS', 'AID': 'AIDS',
        'AMC': 'CSM', 'CSM': 'CSM',
        'CIC': 'CET', 'CET': 'CET',
    };
    if (courseCode) {
        const deptPrefixMatch = courseCode.match(/^\d{2}([A-Z]{3})/);
        if (deptPrefixMatch && COURSE_CODE_BRANCH_MAP[deptPrefixMatch[1]]) {
            const codeBranch = COURSE_CODE_BRANCH_MAP[deptPrefixMatch[1]];
            if (branchMatches.length === 0) {
                branchMatches.push({ code: codeBranch, index: -1 });
            }
        }
    }

    if (branchMatches.length > 0) {
        branchMatches.sort((a, b) => a.index - b.index);
        const unique: string[] = [];
        for (const b of branchMatches) {
            if (!unique.includes(b.code)) unique.push(b.code);
        }
        branch = unique.join(', ');
    }

    // 6. Academic Year Cycle
    let academic_year: string | null = null;
    const ayMatch = headerText.match(/(?:academic\s*year|ay)?\s*[:\-\s]*\b((?:20\d{2})\s*[-–/]\s*(?:20\d{2}|\d{2}))\b/i) ||
                    text.split('\n').slice(0, 25).join('\n').match(/(?:academic\s*year|ay)?\s*[:\-\s]*\b((?:20\d{2})\s*[-–/]\s*(?:20\d{2}|\d{2}))\b/i);
    if (ayMatch) {
        const parts = ayMatch[1].split(/[-–/]/).map((s) => s.trim());
        if (parts.length === 2) {
            const startYear = parts[0];
            const endYear = parts[1].length === 2 ? `${startYear.slice(0, 2)}${parts[1]}` : parts[1];
            academic_year = `${startYear}-${endYear}`;
        }
    }

    // 7. Explicit Examination Year
    const year = extractYearFromHeader(headerText, text, academic_year, examType);

    // 8. Course Name Extraction
    let courseName: string | null = null;
    const isSingleLine = isFilename || linesList.length <= 1;
    if (isSingleLine) {
        if (isFilename && isMeaninglessFilename(text)) {
            courseName = null;
        } else {
            let cleaned = text.replace(/\.pdf$/i, '');
            if (courseCode) {
                cleaned = cleaned.replace(new RegExp(courseCode, 'gi'), '');
            }
            cleaned = cleaned.replace(/\b\d{2}[A-Z]{2,5}\d{2,4}[A-Z]?\b/gi, '');
            cleaned = cleaned.replace(/\b(R(?:13|16|18|20|22|23|24|25|\d{2})[A-Z]?|Sem(?:ester)?\s*\d|SEE|Mid\s*[12]|20\d{2})\b/gi, '');
            cleaned = cleaned.replace(/\b(?:class\s*test\s*[-–]?\s*[12ivx]*|ct\s*[-–]?\s*[12]?|with\s*solutions|solutions|question\s*paper|qp)\b/gi, '');
            cleaned = cleaned.replace(/[-_]+/g, ' ').replace(/\s+/g, ' ').trim();
            if (isValidCourseNameCandidate(cleaned)) {
                courseName = cleaned;
            }
        }
    } else {
        courseName = extractCourseTitle(linesList, courseCode);
    }

    // 9. Note
    let note: string | null = null;
    if (/\b(?:supplementary|supply|supple)\b/i.test(headerText)) {
        note = 'Supplementary';
    } else {
        const slotMatch = headerText.match(/[^\w]*slot\s+([a-z])[^\w]*/i);
        if (slotMatch) {
            note = `Slot ${slotMatch[1].toUpperCase()}`;
        }
    }

    // 10. Session (FN / AN)
    let session: string | null = null;
    const sessionMatch = headerText.match(/\b(FN|AN|Forenoon|Afternoon|Morning|Evening)\b/i) ||
                         headerText.match(/(?:session|time)\s*[:\-\s]*\b([A-Z]+)\b/i);
    if (sessionMatch) {
        const s = sessionMatch[1].toUpperCase();
        session = (s === 'FORENOON' || s === 'MORNING') ? 'FN' : (s === 'AFTERNOON' || s === 'EVENING') ? 'AN' : s;
    }

    // 11. Exam Set / Series
    let exam_set: string | null = null;
    let variant: string | null = null;
    const setMatch = headerText.match(/\b(?:set|series)\s*[-–:]?\s*([A-D]|[1-4])\b/i) ||
                     headerText.match(/\bSet\s*([A-D])\b/i);
    if (setMatch) {
        exam_set = setMatch[1].toUpperCase();
    }
    const variantMatch = headerText.match(/(?:variant|paper\s*code|series)\s*[:\-\s]*([A-Z0-9_\-]+)/i);
    if (variantMatch) {
        variant = variantMatch[1].trim();
    }

    return {
        course_code: courseCode,
        course_name: courseName,
        year,
        exam: examType,
        semester,
        branch,
        regulation,
        academic_year,
        note,
        session,
        exam_set,
        variant
    };
}

