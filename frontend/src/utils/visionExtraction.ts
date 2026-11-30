import type { IQuestionPaper, IQuestionPaperFile, Semester } from "../types/question_paper.ts";
import { isValidCourseNameCandidate, type IExtractedDetails } from "./ocrInference.ts";
import { validateCourseCode, validateExam, validateRegulation, validateSemester, validateYear } from "./validateInput.ts";

export const VISION_CONFIDENCE_THRESHOLD = 0.70;

export interface ExtractionConflict {
    field: string;
    visionValue: string;
    ocrValue: string;
}

export interface ExtractionProvenance {
    method: 'vision' | 'browser_ocr';
    provider_id?: string;
    model_name?: string;
    fallback_used?: boolean;
    fallback_reason?: string;
    supplementary_used?: boolean;
    uncertain_fields?: string[];
    conflicts?: ExtractionConflict[];
}

let lastVisionError: string | null = null;

export function getLastVisionError(): string | null {
    return lastVisionError;
}

export function clearLastVisionError(): void {
    lastVisionError = null;
}

export interface IAutofillResult extends IQuestionPaper {
    provenance: ExtractionProvenance;
}

/**
 * Determines whether a Vision AI result is complete and confident, meaning all
 * required question paper fields (course_code, course_name, regulation, year, exam, semester)
 * are valid and not flagged as uncertain.
 */
export function isVisionResultComplete(visionResult: IAutofillResult | null): boolean {
    if (!visionResult) return false;
    const uncertain = visionResult.provenance?.uncertain_fields || [];
    const required = ['course_code', 'course_name', 'regulation', 'year', 'exam', 'semester'];
    for (const req of required) {
        if (uncertain.includes(req)) return false;
    }

    if (!visionResult.course_code || !validateCourseCode(visionResult.course_code)) return false;
    if (!visionResult.course_name || !isValidCourseNameCandidate(visionResult.course_name)) return false;
    if (!visionResult.regulation || !validateRegulation(visionResult.regulation)) return false;
    if (!visionResult.year || !validateYear(visionResult.year)) return false;
    if (!visionResult.exam || !validateExam(visionResult.exam, true)) return false;
    if (!visionResult.semester || !validateSemester(visionResult.semester)) return false;

    return true;
}

/**
 * Supplements missing or uncertain fields in a partial Vision AI result using browser-based OCR data.
 * Confident Vision fields are strictly locked against Browser OCR overwrite.
 * If OCR provides conflicting candidates on an uncertain field, it remains flagged for user review.
 */
export function supplementVisionWithBrowserOcr(
    visionResult: IAutofillResult,
    pdfDetails: IExtractedDetails,
    filenameDetails: IExtractedDetails | null,
    catalogueLookup?: (code: string) => string | null,
): IAutofillResult {
    const uncertain = new Set<string>(visionResult.provenance?.uncertain_fields || []);
    const conflicts: ExtractionConflict[] = [...(visionResult.provenance?.conflicts || [])];
    let supplementaryUsed = false;

    const result: IAutofillResult = {
        ...visionResult,
        provenance: {
            ...visionResult.provenance,
        },
    };

    const recordConflict = (field: string, visionValue: string, ocrValue: string) => {
        if (!conflicts.some((c) => c.field === field)) {
            conflicts.push({ field, visionValue, ocrValue });
        }
        uncertain.add(field);
    };

    // 1. Course Code
    const isCodeValid = Boolean(result.course_code && validateCourseCode(result.course_code));
    const isCodeUncertain = uncertain.has('course_code');
    const ocrCode = pdfDetails.course_code && validateCourseCode(pdfDetails.course_code)
        ? pdfDetails.course_code.toUpperCase().trim()
        : (filenameDetails?.course_code && validateCourseCode(filenameDetails.course_code)
            ? filenameDetails.course_code.toUpperCase().trim()
            : null);

    if (!isCodeValid || isCodeUncertain) {
        if (ocrCode) {
            if (isCodeValid && isCodeUncertain && result.course_code !== ocrCode) {
                recordConflict('course_code', result.course_code, ocrCode);
            } else {
                uncertain.delete('course_code');
            }
            result.course_code = ocrCode;
            supplementaryUsed = true;
        }
    }

    // 2. Regulation (Focus area)
    const isRegValid = Boolean(result.regulation && validateRegulation(result.regulation));
    const isRegUncertain = uncertain.has('regulation');
    const ocrReg = pdfDetails.regulation && validateRegulation(pdfDetails.regulation)
        ? pdfDetails.regulation.toUpperCase().trim()
        : (filenameDetails?.regulation && validateRegulation(filenameDetails.regulation)
            ? filenameDetails.regulation.toUpperCase().trim()
            : null);

    if (!isRegValid || isRegUncertain) {
        if (ocrReg) {
            if (isRegValid && isRegUncertain && result.regulation !== ocrReg) {
                recordConflict('regulation', result.regulation, ocrReg);
            } else {
                uncertain.delete('regulation');
            }
            result.regulation = ocrReg;
            supplementaryUsed = true;
        }
    } else if (pdfDetails.regulation && validateRegulation(pdfDetails.regulation)) {
        const pdfReg = pdfDetails.regulation.toUpperCase().trim();
        if (result.regulation.toUpperCase().trim() !== pdfReg) {
            // Preserve high-confidence Gemini regulation; flag conflict with OCR for human review
            recordConflict('regulation', result.regulation, pdfReg);
        }
    }

    // 3. Year (Focus area)
    const isYearValid = Boolean(result.year && validateYear(result.year));
    const isYearUncertain = uncertain.has('year');
    const ocrYear = pdfDetails.year && validateYear(pdfDetails.year)
        ? pdfDetails.year
        : (filenameDetails?.year && validateYear(filenameDetails.year)
            ? filenameDetails.year
            : null);

    if (!isYearValid || isYearUncertain) {
        if (ocrYear) {
            if (isYearValid && isYearUncertain && result.year !== ocrYear) {
                recordConflict('year', String(result.year), String(ocrYear));
            } else {
                uncertain.delete('year');
            }
            result.year = ocrYear;
            supplementaryUsed = true;
        }
    } else if (pdfDetails.year && validateYear(pdfDetails.year) && result.year !== pdfDetails.year) {
        // Preserve high-confidence Gemini year; flag conflict with OCR for human review
        recordConflict('year', String(result.year), String(pdfDetails.year));
    }

    // 4. Exam
    const isExamValid = Boolean(result.exam && validateExam(result.exam, true));
    const isExamUncertain = uncertain.has('exam');
    const ocrExamRaw = pdfDetails.exam && validateExam(pdfDetails.exam, true)
        ? pdfDetails.exam
        : (filenameDetails?.exam && validateExam(filenameDetails.exam, true)
            ? filenameDetails.exam
            : null);

    if (!isExamValid || isExamUncertain) {
        if (ocrExamRaw) {
            const canonExam = normalizeCanonicalExam(ocrExamRaw);
            if (isExamValid && isExamUncertain && result.exam !== canonExam) {
                recordConflict('exam', result.exam, canonExam);
            } else {
                uncertain.delete('exam');
            }
            result.exam = canonExam;
            supplementaryUsed = true;
        }
    } else if (pdfDetails.exam && validateExam(pdfDetails.exam, true)) {
        const canonPdfExam = normalizeCanonicalExam(pdfDetails.exam);
        if (canonPdfExam && result.exam !== canonPdfExam) {
            recordConflict('exam', result.exam, canonPdfExam);
        }
    }

    // 5. Semester
    const isSemValid = Boolean(result.semester && validateSemester(result.semester));
    const isSemUncertain = uncertain.has('semester');
    const ocrSem = pdfDetails.semester && validateSemester(pdfDetails.semester)
        ? String(pdfDetails.semester)
        : (filenameDetails?.semester && validateSemester(filenameDetails.semester)
            ? String(filenameDetails.semester)
            : null);

    if (!isSemValid || isSemUncertain) {
        if (ocrSem) {
            if (isSemValid && isSemUncertain && String(result.semester) !== ocrSem) {
                recordConflict('semester', String(result.semester), ocrSem);
            } else {
                uncertain.delete('semester');
            }
            result.semester = ocrSem;
            supplementaryUsed = true;
        }
    } else if (pdfDetails.semester && validateSemester(pdfDetails.semester)) {
        const pdfSem = String(pdfDetails.semester);
        if (String(result.semester) !== pdfSem) {
            recordConflict('semester', String(result.semester), pdfSem);
        }
    }

    // 6. Course Name
    const isNameValid = isValidCourseNameCandidate(result.course_name);
    const isNameUncertain = uncertain.has('course_name');
    if (!isNameValid || isNameUncertain) {
        let nameCandidate: string | null = null;
        if (isValidCourseNameCandidate(pdfDetails.course_name)) {
            nameCandidate = pdfDetails.course_name;
        } else if (result.course_code && catalogueLookup) {
            const cat = catalogueLookup(result.course_code);
            if (isValidCourseNameCandidate(cat)) {
                nameCandidate = cat;
            }
        } else if (isValidCourseNameCandidate(filenameDetails?.course_name)) {
            nameCandidate = filenameDetails?.course_name || null;
        }

        if (nameCandidate) {
            if (isNameValid && isNameUncertain && result.course_name.toLowerCase() !== nameCandidate.toLowerCase()) {
                recordConflict('course_name', result.course_name, nameCandidate);
            } else {
                uncertain.delete('course_name');
            }
            result.course_name = nameCandidate;
            supplementaryUsed = true;
        }
    }

    // 7. Optional supplementary fields (branch, academic_year, note, session, exam_set, variant)
    if (!result.branch && (pdfDetails.branch || filenameDetails?.branch)) {
        result.branch = pdfDetails.branch || filenameDetails?.branch || '';
        supplementaryUsed = true;
    }
    if (!result.academic_year && (pdfDetails.academic_year || filenameDetails?.academic_year)) {
        result.academic_year = pdfDetails.academic_year || filenameDetails?.academic_year || '';
        supplementaryUsed = true;
    }
    if (!result.note && (pdfDetails.note || filenameDetails?.note)) {
        result.note = pdfDetails.note || filenameDetails?.note || '';
        supplementaryUsed = true;
    }
    if (!result.session && (pdfDetails.session || filenameDetails?.session)) {
        result.session = pdfDetails.session || filenameDetails?.session || '';
        supplementaryUsed = true;
    }
    if (!result.exam_set && (pdfDetails.exam_set || filenameDetails?.exam_set)) {
        result.exam_set = pdfDetails.exam_set || filenameDetails?.exam_set || '';
        supplementaryUsed = true;
    }
    if (!result.variant && (pdfDetails.variant || filenameDetails?.variant)) {
        result.variant = pdfDetails.variant || filenameDetails?.variant || '';
        supplementaryUsed = true;
    }

    result.provenance = {
        ...result.provenance,
        method: 'vision',
        supplementary_used: supplementaryUsed,
        uncertain_fields: Array.from(uncertain),
        ...(conflicts.length > 0 ? { conflicts } : {}),
    };

    return result;
}

/**
 * Normalizes legacy or variant exam strings into the 4 canonical categories:
 * - Mid 1 ('mid1')
 * - Mid 2 ('mid2')
 * - SEE ('see')
 * - Supplementary ('supplementary')
 */
export function normalizeCanonicalExam(rawExam: string | null | undefined): string {
    if (!rawExam) return '';
    const e = rawExam.trim().toLowerCase();
    const collapsed = e.replace(/[^a-z0-9]+/g, ' ').trim();
    const tokens = collapsed.split(/\s+/).filter(Boolean);
    const hasToken = (t: string) => tokens.includes(t);

    if (
        ['mid1', 'mid-1', 'midsem1', 'cie1', 'cie-1', 'i-mid', 'imid', 'ct1', 'ct-1', 'ct 1', 'class_test_1', 'class_test_i', 'class-test-1', 'class-test-i', 'class test 1', 'class test-i', 'class test i'].includes(e)
        || ['mid 1', 'mid sem 1', 'mid semester 1', 'cie 1', 'class test 1', 'class test i', 'ct 1', 'ct i'].includes(collapsed)
    ) {
        return 'mid1';
    }
    if (
        ['mid2', 'mid-2', 'midsem2', 'cie2', 'cie-2', 'ii-mid', 'iimid', 'ct2', 'ct-2', 'ct 2', 'class_test_2', 'class_test_ii', 'class-test-2', 'class-test-ii', 'class test 2', 'class test-ii', 'class test ii'].includes(e)
        || ['mid 2', 'mid sem 2', 'mid semester 2', 'cie 2', 'class test 2', 'class test ii', 'ct 2', 'ct ii'].includes(collapsed)
    ) {
        return 'mid2';
    }
    // Prioritize explicit Supplementary / Supply over generic Backlog
    if (hasToken('supplementary') || hasToken('supply') || hasToken('supple')) {
        return 'supplementary';
    }
    // SEE includes Main / Backlog, Regular / Backlog, and Backlog Examination per CBIT convention
    if (
        ['see', 'endsem', 'main', 'regular', 'backlog', 'semester-end', 'semester_end'].includes(e)
        || hasToken('see')
        || hasToken('endsem')
        || hasToken('main')
        || hasToken('regular')
        || hasToken('backlog')
        || collapsed.includes('semester end')
        || collapsed.includes('end sem')
    ) {
        return 'see';
    }
    return rawExam;
}

/**
 * Splits a branch segment on `&` and case-insensitive `and` at parenthesis depth 0,
 * while recombining known compound department names such as `AI & DS`, `AI AND DS`,
 * `AI & ML`, and `Artificial Intelligence & Data Science`.
 */
function splitBranchConjunctions(segment: string): string[] {
    const rawParts: string[] = [];
    let depth = 0;
    let start = 0;
    let i = 0;

    while (i < segment.length) {
        const ch = segment[i];
        if (ch === '(') {
            depth++;
            i++;
        } else if (ch === ')' && depth > 0) {
            depth--;
            i++;
        } else if (ch === '&' && depth === 0) {
            const slice = segment.slice(start, i).trim();
            if (slice) rawParts.push(slice);
            i++;
            start = i;
        } else if (
            depth === 0 &&
            (ch === 'a' || ch === 'A') &&
            i > 0 &&
            /\s/.test(segment[i - 1]) &&
            /^and\s/i.test(segment.slice(i))
        ) {
            const slice = segment.slice(start, i).trim();
            if (slice) rawParts.push(slice);
            i += 3;
            start = i;
        } else {
            i++;
        }
    }

    const tail = segment.slice(start).trim();
    if (tail) rawParts.push(tail);

    const merged: string[] = [];
    for (let idx = 0; idx < rawParts.length; idx++) {
        if (idx + 1 < rawParts.length) {
            const left = rawParts[idx].trim().toUpperCase();
            const right = rawParts[idx + 1].trim().toUpperCase();
            if (left === 'AI' && right === 'DS') {
                merged.push('AI&DS');
                idx++;
                continue;
            }
            if (left === 'AI' && right === 'ML') {
                merged.push('AI&ML');
                idx++;
                continue;
            }
            if (left === 'ARTIFICIAL INTELLIGENCE' && right === 'DATA SCIENCE') {
                merged.push('ARTIFICIAL INTELLIGENCE & DATA SCIENCE');
                idx++;
                continue;
            }
            if (left === 'ARTIFICIAL INTELLIGENCE' && right === 'MACHINE LEARNING') {
                merged.push('CSE (AI & ML)');
                idx++;
                continue;
            }
        }
        merged.push(rawParts[idx]);
    }
    return merged;
}

/**
 * Normalizes recognized CBIT branch aliases (including compound `AI&DS` -> `AIDS` and
 * parenthesized variants like `CSE (IoT, CSBCT)` -> `CET`) into canonical department codes
 * while leaving unrelated CSE, AI, DS, or specialization branches intact.
 */
export function normalizeCanonicalBranch(rawBranch: string | null | undefined): string {
    if (!rawBranch) return '';
    let trimmed = rawBranch.trim();
    if (!trimmed) return '';

    // Strip outer wrapping parentheses only if they enclose the entire string
    if (trimmed.startsWith('(') && trimmed.endsWith(')') && trimmed.length >= 2) {
        let depth = 0;
        let wrapsAll = true;
        for (let i = 0; i < trimmed.length; i++) {
            if (trimmed[i] === '(') depth++;
            else if (trimmed[i] === ')') {
                depth--;
                if (depth === 0 && i < trimmed.length - 1) {
                    wrapsAll = false;
                    break;
                }
            }
        }
        if (wrapsAll) {
            trimmed = trimmed.slice(1, -1).trim();
        }
    }

    // Split on commas and slashes only at parenthesis depth 0 so `CSE (IoT, CSBCT)` stays intact
    const segments: string[] = [];
    let depth = 0;
    let start = 0;
    for (let i = 0; i < trimmed.length; i++) {
        const ch = trimmed[i];
        if (ch === '(') depth++;
        else if (ch === ')' && depth > 0) depth--;
        else if ((ch === ',' || ch === '/') && depth === 0) {
            const part = trimmed.slice(start, i).trim();
            if (part) segments.push(part);
            start = i + 1;
        }
    }
    const tail = trimmed.slice(start).trim();
    if (tail) segments.push(tail);

    const out: string[] = [];
    for (const seg of segments) {
        for (const tok of splitBranchConjunctions(seg)) {
            const upper = tok.trim().toUpperCase().replace(/\s+/g, ' ');
            const compact = upper.replace(/\s+/g, '');
            let canonical = tok.trim();
            if (
                compact === 'CSBCT' ||
                compact === 'CSE(IOT,CSBCT)' ||
                compact === 'CSE(IOT&CSBCT)' ||
                compact === 'CSE(IOT/CSBCT)' ||
                compact === 'CSE(IOTANDCSBCT)' ||
                compact === 'CSE(CSBCT,IOT)' ||
                compact === 'CSE(CSBCT&IOT)' ||
                compact === 'CSE-IOT-CSBCT' ||
                compact === 'CSE(CSBCT)' ||
                compact === 'CSE(IOT)' ||
                compact === 'CSE-IOT' ||
                compact === 'CSE-CET' ||
                compact === 'CS-IOT' ||
                compact === 'CSIOT' ||
                compact === 'IOT' ||
                compact === 'CET'
            ) {
                canonical = 'CET';
            } else if (
                compact === 'AIDS' ||
                compact === 'AI&DS' ||
                compact === 'AI-DS' ||
                compact === 'AI_DS' ||
                compact === 'AD' ||
                upper === 'AI AND DS' ||
                upper === 'ARTIFICIAL INTELLIGENCE & DATA SCIENCE' ||
                upper === 'ARTIFICIAL INTELLIGENCE AND DATA SCIENCE'
            ) {
                canonical = 'AIDS';
            } else if (
                compact === 'CSM' ||
                compact === 'AIML' ||
                compact === 'AI&ML' ||
                compact === 'CSE(AIML)' ||
                compact === 'CSE-AIML' ||
                compact === 'CSE(AI&ML)' ||
                compact === 'CSE-AI&ML'
            ) {
                canonical = 'CSM';
            }
            if (canonical && !out.includes(canonical)) {
                out.push(canonical);
            }
        }
    }
    return out.join(', ');
}

/**
 * Merges extracted metadata with an existing question paper record,
 * strictly preserving any fields the user has manually edited.
 */
export function mergeUserEditedFields(
    existing: IQuestionPaperFile,
    extracted: IQuestionPaper,
    isUserEdited: boolean
): IQuestionPaperFile {
    if (!isUserEdited) {
        return {
            ...extracted,
            file: existing.file,
        };
    }

    return {
        ...extracted,
        course_code: existing.course_code || extracted.course_code,
        course_name: existing.course_name || extracted.course_name,
        year: existing.year !== 0 ? existing.year : extracted.year,
        semester: existing.semester || extracted.semester,
        exam: existing.exam || extracted.exam,
        branch: existing.branch || extracted.branch,
        regulation: existing.regulation || extracted.regulation,
        academic_year: existing.academic_year || extracted.academic_year,
        note: existing.note || extracted.note,
        session: existing.session || extracted.session,
        exam_set: existing.exam_set || extracted.exam_set,
        variant: existing.variant || extracted.variant,
        file: existing.file,
    };
}

/**
 * Attempts backend Vision OCR extraction at `POST /vision/extract`.
 * Returns null if vision is unavailable, unconfigured, network is down, or extraction fails,
 * prompting immediate fallback to in-browser extraction.
 */
export async function extractMetadataFromBackendVision(
    file: File,
    signal?: AbortSignal,
    catalogueLookup?: (code: string) => string | null,
): Promise<IAutofillResult | null> {
    try {
        const formData = new FormData();
        formData.append("file", file);

        const controller = new AbortController();
        const timeoutId = setTimeout(() => controller.abort(), 60000); // 60-second safety timeout covering backend processing + potential retry

        const onAbort = () => controller.abort();
        if (signal) {
            signal.addEventListener("abort", onAbort);
        }

        const backendUrl = (typeof import.meta !== "undefined" && import.meta.env?.VITE_BACKEND_URL) || "";
        const url = `${backendUrl ? backendUrl + "/" : ""}vision/extract`;
        const startedAt = Date.now();
        console.info("[Vision Extraction] Request started:", { url, fileName: file.name, fileSize: file.size });

        const response = await fetch(url, {
            method: "POST",
            body: formData,
            signal: controller.signal,
        });

        clearTimeout(timeoutId);
        if (signal) {
            signal.removeEventListener("abort", onAbort);
        }

        const durationMs = Date.now() - startedAt;
        console.info("[Vision Extraction] Response received:", { url, status: response.status, ok: response.ok, durationMs });

        if (!response.ok) {
            lastVisionError = `Backend vision service returned HTTP ${response.status}`;
            console.warn("[Vision Extraction]", lastVisionError);
            return null;
        }

        const json = await response.json();
        console.info("[Vision Extraction] Parsed payload:", {
            topStatus: json?.status,
            dataStatus: json?.data?.status,
            provider: json?.data?.execution?.provider_id,
            model: json?.data?.execution?.model_name,
        });
        if (json.status === "vision_unavailable" || json.data?.status === "vision_unavailable") {
            const reason = json.data?.reason || json.message || "Vision AI unavailable";
            lastVisionError = reason;
            console.warn("[Vision Extraction] Vision unavailable or failed:", reason);
            return null;
        }

        if (json.status === "success" && json.data?.status === "success" && json.data?.metadata) {
            lastVisionError = null;
            const meta = json.data.metadata;
            const exec = json.data.execution;

            const uncertain_fields: string[] = [];
            const checkField = (name: string, field: any) => {
                if (
                    !field ||
                    field.is_uncertain ||
                    field.value === null ||
                    field.value === undefined ||
                    (typeof field.confidence === "number" && field.confidence < VISION_CONFIDENCE_THRESHOLD)
                ) {
                    uncertain_fields.push(name);
                }
            };

            checkField("course_code", meta.course_code);
            checkField("course_name", meta.course_name);
            checkField("regulation", meta.regulation);
            checkField("exam", meta.exam);
            checkField("semester", meta.semester);
            checkField("year", meta.year);

            let course_code = meta.course_code?.value ? String(meta.course_code.value).trim().toUpperCase() : '';
            if (course_code && !validateCourseCode(course_code)) {
                course_code = '';
                if (!uncertain_fields.includes("course_code")) uncertain_fields.push("course_code");
            }

            let course_name = meta.course_name?.value ? String(meta.course_name.value).trim() : '';
            if (!isValidCourseNameCandidate(course_name)) {
                const catCourse = catalogueLookup ? catalogueLookup(course_code) : null;
                if (isValidCourseNameCandidate(catCourse)) {
                    course_name = catCourse;
                } else {
                    course_name = '';
                    if (!uncertain_fields.includes("course_name")) uncertain_fields.push("course_name");
                }
            }

            const rawExam = meta.exam?.value ? String(meta.exam.value) : '';
            const exam = normalizeCanonicalExam(rawExam);

            const regulation = meta.regulation?.value ? String(meta.regulation.value).trim().toUpperCase() : '';
            const branch = meta.branch?.value ? normalizeCanonicalBranch(String(meta.branch.value)) : '';
            const semester = meta.semester?.value ? String(meta.semester.value) : '';
            const year = meta.year?.value ? Number(meta.year.value) : 0;
            const academic_year = meta.academic_year?.value ? String(meta.academic_year.value).trim() : '';
            const note = meta.note?.value ? String(meta.note.value).trim() : '';
            const session = meta.session?.value ? String(meta.session.value).trim() : '';
            const exam_set = meta.exam_set?.value ? String(meta.exam_set.value).trim() : '';
            const variant = meta.variant?.value ? String(meta.variant.value).trim() : '';

            return {
                course_code,
                course_name,
                year,
                exam,
                semester,
                branch,
                regulation,
                academic_year,
                note,
                session,
                exam_set,
                variant,
                provenance: {
                    method: 'vision',
                    provider_id: exec?.provider_id || 'vision',
                    model_name: exec?.model_name || 'vision-model',
                    fallback_used: false,
                    uncertain_fields,
                },
            };
        }

        return null;
    } catch (err) {
        lastVisionError = err instanceof Error ? err.message : "Vision extraction network request failed";
        console.warn("[Vision Extraction] Network or extraction error:", lastVisionError);
        return null;
    }
}
