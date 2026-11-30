import COURSE_CODE_MAP from "../data/courses.json" with { type: "json" };
import { Exam, IQuestionPaper, IQuestionPaperFile, Semester } from "../types/question_paper";
import * as pdfjs from 'pdfjs-dist';
import pdfWorker from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import Tesseract from 'tesseract.js';
import { validateCourseCode, validateExam, validateRegulation, validateSemester, validateYear } from "./validateInput";

// Set the pdfjs worker source
pdfjs.GlobalWorkerOptions.workerSrc = pdfWorker;

export const sanitizeQP = async (qp: IQuestionPaperFile) => {
    const sanitizedFilename = qp.file.name
        .replace(/[^\w\d\_]/g, "-")
        .replace(/\$+/g, "$");

    return {
        ...qp,
        file_name: sanitizedFilename,
        file: qp.file,
    };
};

export function getCourseFromCode<K extends keyof typeof COURSE_CODE_MAP>(code: string): typeof COURSE_CODE_MAP[K] | null {
    if (code.toUpperCase() in COURSE_CODE_MAP) {
        return COURSE_CODE_MAP[code.toUpperCase() as keyof typeof COURSE_CODE_MAP];
    } else {
        return null;
    }
};

export function getCodeFromCourse<K extends keyof typeof COURSE_CODE_MAP>(course: string): K | null {
    const index = Object.values(COURSE_CODE_MAP).indexOf(course);

    if (index !== -1) {
        return Object.keys(COURSE_CODE_MAP)[index] as K;
    } else {
        return null;
    }
};

export {
    type ExtractionProvenance,
    type IAutofillResult,
    extractMetadataFromBackendVision,
    getLastVisionError,
    normalizeCanonicalExam,
    mergeUserEditedFields,
    isVisionResultComplete,
    supplementVisionWithBrowserOcr,
} from "./visionExtraction";
import {
    ExtractionProvenance,
    IAutofillResult,
    extractMetadataFromBackendVision,
    getLastVisionError,
    normalizeCanonicalExam,
    mergeUserEditedFields,
    isVisionResultComplete,
    supplementVisionWithBrowserOcr,
} from "./visionExtraction";

export {
    extractDetailsFromText,
    extractRegulationFromHeader,
    extractYearFromHeader,
    reconstructTextFromContent,
    isMeaninglessFilename,
    isValidCourseNameCandidate,
    type IExtractedDetails
} from "./ocrInference";
import {
    extractDetailsFromText,
    extractRegulationFromHeader,
    extractYearFromHeader,
    reconstructTextFromContent,
    isMeaninglessFilename,
    isValidCourseNameCandidate,
    IExtractedDetails
} from "./ocrInference";

function findTopLeftBox(sourceCanvas: HTMLCanvasElement): { left: number; top: number; width: number; height: number } | null {
    const maxW = Math.floor(sourceCanvas.width * 0.35);
    const maxH = Math.floor(sourceCanvas.height * 0.18);
    const ctx = sourceCanvas.getContext('2d');
    if (!ctx) return null;
    const imgData = ctx.getImageData(0, 0, maxW, maxH);
    const d = imgData.data;

    // Find horizontal lines of dark pixels (width between 30 and 180)
    const hLines: { y: number; x0: number; x1: number }[] = [];
    for (let y = 10; y < maxH - 10; y++) {
        let start = -1;
        for (let x = 10; x < maxW - 10; x++) {
            const idx = (y * maxW + x) * 4;
            const isDark = (d[idx] + d[idx + 1] + d[idx + 2]) / 3 < 150;
            if (isDark) {
                if (start === -1) start = x;
            } else {
                if (start !== -1) {
                    if (x - start >= 30 && x - start <= 180) {
                        hLines.push({ y, x0: start, x1: x });
                    }
                    start = -1;
                }
            }
        }
    }

    // Find pair of horizontal lines forming the top and bottom of the box
    for (let i = 0; i < hLines.length; i++) {
        for (let j = i + 1; j < hLines.length; j++) {
            const top = hLines[i];
            const bot = hLines[j];
            const dy = bot.y - top.y;
            if (dy >= 25 && dy <= 90) {
                const overlapX0 = Math.max(top.x0, bot.x0);
                const overlapX1 = Math.min(top.x1, bot.x1);
                if (overlapX1 - overlapX0 >= 30) {
                    return {
                        left: overlapX0,
                        top: top.y,
                        width: overlapX1 - overlapX0,
                        height: dy
                    };
                }
            }
        }
    }
    return null;
}

export async function extractTextFromPDF(pdfData: ArrayBuffer): Promise<string> {
    const pdf = await pdfjs.getDocument({ data: pdfData }).promise;
    const page = await pdf.getPage(1);

    // Fast path: check if PDF has native embedded text (born-digital PDF)
    try {
        const textContent = await page.getTextContent();
        const embeddedText = reconstructTextFromContent(textContent.items);

        if (embeddedText.trim().length > 50) {
            return embeddedText;
        }
    } catch {
        // Fall back to OCR if textContent extraction fails
    }

    // Scanned image PDF: render at scale 2.0 for higher OCR fidelity (in browser environments)
    if (typeof document !== 'undefined') {
        try {
            const viewport = page.getViewport({ scale: 2.0 });
            const canvas = document.createElement('canvas');
            const context = canvas.getContext('2d')!;

            canvas.width = Math.floor(viewport.width);
            canvas.height = Math.floor(viewport.height);

            // Ensure opaque white background before rendering PDF
            context.fillStyle = '#ffffff';
            context.fillRect(0, 0, canvas.width, canvas.height);

            await page.render({ canvasContext: context, viewport: viewport }).promise;

            const worker = await Tesseract.createWorker('eng');

            // 1. Check for boxed regulation in the top-left corner (common in CBIT exam papers e.g. [ R22 ], [ R20 ])
            let boxedRegText = '';
            const box = findTopLeftBox(canvas);
            if (box) {
                const insetX = 4;
                const insetY = 4;
                const boxCanvas = document.createElement('canvas');
                boxCanvas.width = Math.max(10, box.width - insetX * 2);
                boxCanvas.height = Math.max(10, box.height - insetY * 2);
                const bCtx = boxCanvas.getContext('2d');
                if (bCtx) {
                    bCtx.drawImage(
                        canvas,
                        box.left + insetX, box.top + insetY, boxCanvas.width, boxCanvas.height,
                        0, 0, boxCanvas.width, boxCanvas.height
                    );
                    await worker.setParameters({
                        tessedit_pageseg_mode: '6' as any,
                    });
                    const bRes = await worker.recognize(boxCanvas);
                    const parsedBoxReg = extractRegulationFromHeader(bRes?.data?.text || '');
                    if (parsedBoxReg) {
                        boxedRegText = parsedBoxReg;
                    }
                }
            }

            // 2. Full-page OCR
            await worker.setParameters({
                tessedit_pageseg_mode: '3' as any,
            });
            let res = await worker.recognize(canvas);
            let text = res?.data?.text || '';

            // If full-page OCR missed the regulation, check top-left area with PSM 6
            if (!boxedRegText && !extractRegulationFromHeader(text)) {
                const topLeftRect = {
                    left: 0,
                    top: 0,
                    width: Math.floor(canvas.width * 0.35),
                    height: Math.floor(canvas.height * 0.18),
                };
                await worker.setParameters({
                    tessedit_pageseg_mode: '6' as any,
                });
                const tlRes = await worker.recognize(canvas, { rectangle: topLeftRect });
                const parsedTlReg = extractRegulationFromHeader(tlRes?.data?.text || '');
                if (parsedTlReg) {
                    boxedRegText = parsedTlReg;
                }
            }

            if (boxedRegText) {
                text = `${boxedRegText}\n${text}`;
            }

            // 3. If full-page OCR returned minimal text (e.g. phone camera photos where dark desk borders confuse Otsu binarization),
            // crop the header region (top 55% with 12% left/right margin inset) where question paper metadata is printed
            if (text.trim().length < 50) {
                const headerRect = {
                    left: Math.floor(canvas.width * 0.12),
                    top: Math.floor(canvas.height * 0.05),
                    width: Math.floor(canvas.width * 0.76),
                    height: Math.floor(canvas.height * 0.55),
                };
                await worker.setParameters({
                    tessedit_pageseg_mode: '3' as any,
                });
                const headerRes = await worker.recognize(canvas, { rectangle: headerRect });
                const headerText = headerRes?.data?.text || '';
                if (headerText.trim().length > text.trim().length) {
                    text = headerText;
                }
            }

            await worker.terminate();
            return text;
        } catch (ocrErr) {
            console.error("Canvas OCR Error:", ocrErr);
        }
    }

    return '';
}

async function getAutofillDataFromPDF(file: File): Promise<IExtractedDetails> {
    try {
        const pdfData = await file.arrayBuffer();
        const text = await extractTextFromPDF(pdfData);
        return extractDetailsFromText(text);
    } catch (e) {
        console.error("Error extracting details from PDF: ", e);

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
}

export const autofillData = async (
    filename: string, file: File, signal?: AbortSignal,
): Promise<IAutofillResult> => {
    // 1. Attempt backend Vision AI first (primary extractor)
    const visionResult = await extractMetadataFromBackendVision(file, signal, getCourseFromCode);
    if (visionResult !== null) {
        const isComplete = isVisionResultComplete(visionResult);
        console.info("[Autofill] Vision metadata accepted:", {
            provider: visionResult.provenance.provider_id,
            model: visionResult.provenance.model_name,
            isComplete,
            uncertain_fields: visionResult.provenance.uncertain_fields,
            fields: {
                course_code: visionResult.course_code,
                course_name: visionResult.course_name,
                regulation: visionResult.regulation,
                year: visionResult.year,
                exam: visionResult.exam,
                semester: visionResult.semester,
            },
        });
        // Fast path: if Vision AI returned all required confident fields, return immediately.
        // No Browser OCR (PDF.js text/canvas or Tesseract.js) runs.
            if (isComplete) {
                return visionResult;
            }

            // Supplementary path: Vision succeeded but is missing required fields or has uncertainties.
            // Run Browser OCR strictly to supplement missing or uncertain fields.
            console.info("[Autofill] Vision partial/uncertain; running Browser OCR strictly for missing/uncertain fields:", visionResult.provenance.uncertain_fields);
            const pdfDetails = await getAutofillDataFromPDF(file);
            const dotIndex = filename.lastIndexOf(".");
            const baseFilename = dotIndex !== -1 ? filename.substring(0, dotIndex) : filename;
            const isMeaningless = isMeaninglessFilename(baseFilename);
            const filenameDetails = isMeaningless ? null : extractDetailsFromText(baseFilename, true);

            return supplementVisionWithBrowserOcr(visionResult, pdfDetails, filenameDetails, getCourseFromCode);
        }

        // 2. Full fallback path: Vision AI unavailable, unconfigured, network failure, or timeout.
        // Execute browser-based extraction (PDF.js text/canvas + Tesseract.js).
        const fallbackReason = getLastVisionError();
        console.warn("[Autofill] Vision returned null; falling back to Browser OCR. Reason:", fallbackReason);
        const pdfDetails = await getAutofillDataFromPDF(file);
        // 3. Extract details from filename strictly as fallback (if filename contains meaningful course info)
        const dotIndex = filename.lastIndexOf(".");
        const baseFilename = dotIndex !== -1 ? filename.substring(0, dotIndex) : filename;

        const isMeaningless = isMeaninglessFilename(baseFilename);
        const filenameDetails = isMeaningless
            ? {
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
            }
            : extractDetailsFromText(baseFilename, true);

        // Priority: PDF extraction first, then filename fallback
        const pdfOrFilenameFallback = <T>(
            pdfData: T | null,
            filenameData: T | null,
            validator: (data: T) => boolean,
            fallback: T
        ): T => {
            if (pdfData !== null && validator(pdfData)) {
                return pdfData;
            }
            if (filenameData !== null && validator(filenameData)) {
                return filenameData;
            }
            return fallback;
        };

        const course_code = pdfOrFilenameFallback(
            pdfDetails.course_code,
            filenameDetails.course_code,
            validateCourseCode,
            ''
        );

        // If examination year is missing or uncertain, fallback to 0 (unassigned) requiring review
        const year = pdfOrFilenameFallback(
            pdfDetails.year,
            filenameDetails.year,
            validateYear,
            0
        );

        // Uncertain examination types must remain reviewable; do not silently guess mid1
        const rawExam = pdfOrFilenameFallback(
            pdfDetails.exam,
            filenameDetails.exam,
            validateExam,
            ''
        );
        const exam = normalizeCanonicalExam(rawExam);

        // Uncertain semesters must remain reviewable; do not silently guess semester 1
        const semester = pdfOrFilenameFallback<Semester | "">(
            pdfDetails.semester ?? null,
            filenameDetails.semester ?? null,
            (s) => validateSemester(s),
            ''
        );

        const branch = pdfDetails.branch || filenameDetails.branch || '';

        // Uncertain regulations must remain reviewable - do not invent/default if absent
        const regulation = pdfOrFilenameFallback(
            pdfDetails.regulation,
            filenameDetails.regulation,
            validateRegulation,
            ''
        );

        const academic_year = pdfDetails.academic_year ?? filenameDetails.academic_year ?? '';
        const note = pdfOrFilenameFallback(
            pdfDetails.note,
            filenameDetails.note,
            (n) => n !== null,
            ''
        );
        const session = pdfDetails.session ?? filenameDetails.session ?? '';
        const exam_set = pdfDetails.exam_set ?? filenameDetails.exam_set ?? '';
        const variant = pdfDetails.variant ?? filenameDetails.variant ?? '';

        // Course title priority:
        // 1. Explicitly extracted subject title from PDF header
        // 2. Catalogue lookup using verified course_code
        // 3. Filename-derived course title (only if valid course name)
        // 4. Fallback empty '' (unresolved)
        let course_name = '';
        if (isValidCourseNameCandidate(pdfDetails.course_name)) {
            course_name = pdfDetails.course_name;
        } else {
            const catalogueCourse = getCourseFromCode(course_code);
            if (isValidCourseNameCandidate(catalogueCourse)) {
                course_name = catalogueCourse;
            } else if (isValidCourseNameCandidate(filenameDetails.course_name)) {
                course_name = filenameDetails.course_name;
            }
        }

        const uncertain_fields: string[] = [];
        if (!course_code || !validateCourseCode(course_code)) uncertain_fields.push("course_code");
        if (!course_name || !isValidCourseNameCandidate(course_name)) uncertain_fields.push("course_name");
        if (!regulation || !validateRegulation(regulation)) uncertain_fields.push("regulation");
        if (!year || !validateYear(year)) uncertain_fields.push("year");
        if (!exam || !validateExam(exam, true)) uncertain_fields.push("exam");
        if (!semester || !validateSemester(semester)) uncertain_fields.push("semester");

        const qpDetails: IAutofillResult = {
            course_code,
            year,
            exam,
            semester,
            branch,
            regulation,
            academic_year,
            course_name,
            note,
            session,
            exam_set,
            variant,
            provenance: {
                method: 'browser_ocr',
                fallback_used: true,
                fallback_reason: fallbackReason || undefined,
                uncertain_fields,
            },
        };

        return qpDetails;
    };
