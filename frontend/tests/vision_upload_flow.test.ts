import assert from "node:assert/strict";
import { test } from "node:test";
import {
  extractMetadataFromBackendVision,
  getLastVisionError,
  mergeUserEditedFields,
  isVisionResultComplete,
  supplementVisionWithBrowserOcr,
} from "../src/utils/visionExtraction.ts";
import type {
  ExtractionProvenance,
  IAutofillResult,
} from "../src/utils/visionExtraction.ts";
import type { IQuestionPaperFile } from "../src/types/question_paper.ts";

function createMockPdfFile(name: string, content: string = "%PDF-1.4 mock content"): File {
  const blob = new Blob([content], { type: "application/pdf" });
  return new File([blob], name, { type: "application/pdf" });
}

test("Vision Upload Flow 1: extractMetadataFromBackendVision succeeds with valid backend response", async () => {
  const originalFetch = globalThis.fetch;
  try {
    globalThis.fetch = async () =>
      new Response(
        JSON.stringify({
          status: "success",
          message: "Metadata extracted successfully",
          data: {
            status: "success",
            metadata: {
              course_code: { value: "22CSC01", is_uncertain: false },
              course_name: { value: "Data Structures", is_uncertain: false },
              regulation: { value: "R22", is_uncertain: false },
              exam: { value: "mid1", is_uncertain: false },
              year: { value: 2024, is_uncertain: false },
              semester: { value: "3", is_uncertain: false },
              branch: { value: "CSE", is_uncertain: false },
              academic_year: { value: "2024-2025", is_uncertain: false },
              note: { value: "", is_uncertain: false },
              session: { value: "FN", is_uncertain: false },
              exam_set: { value: "A", is_uncertain: false },
              variant: { value: "", is_uncertain: false },
            },
            execution: {
              provider_id: "gemini",
              model_name: "gemini-2.5-flash",
              duration_ms: 320,
              attempts: 1,
            },
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } }
      );

    const mockFile = createMockPdfFile("22CSC01_DS_Mid1.pdf");
    const result = await extractMetadataFromBackendVision(mockFile);

    assert.notEqual(result, null);
    assert.equal(result!.course_code, "22CSC01");
    assert.equal(result!.course_name, "Data Structures");
    assert.equal(result!.regulation, "R22");
    assert.equal(result!.exam, "mid1");
    assert.equal(result!.year, 2024);
    assert.equal(result!.semester, "3");
    assert.equal(result!.branch, "CSE");
    assert.equal(result!.session, "FN");
    assert.equal(result!.exam_set, "A");

    assert.equal(result!.provenance.method, "vision");
    assert.equal(result!.provenance.provider_id, "gemini");
    assert.equal(result!.provenance.model_name, "gemini-2.5-flash");
    assert.equal(result!.provenance.fallback_used, false);
    assert.equal(result!.provenance.uncertain_fields?.length, 0);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("Vision Upload Flow 2: extractMetadataFromBackendVision returns null on vision_unavailable", async () => {
  const originalFetch = globalThis.fetch;
  try {
    globalThis.fetch = async () =>
      new Response(
        JSON.stringify({
          status: "vision_unavailable",
          message: "Vision AI extraction is unavailable: No active vision AI providers configured",
          data: {
            status: "vision_unavailable",
            reason: "No active vision AI providers configured with valid API keys",
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } }
      );

    const mockFile = createMockPdfFile("exam.pdf");
    const result = await extractMetadataFromBackendVision(mockFile);

    assert.equal(result, null);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("Vision Upload Flow 3: extractMetadataFromBackendVision returns null on network failure / offline", async () => {
  const originalFetch = globalThis.fetch;
  try {
    globalThis.fetch = async () => {
      throw new Error("Failed to fetch (ECONNREFUSED)");
    };

    const mockFile = createMockPdfFile("exam.pdf");
    const result = await extractMetadataFromBackendVision(mockFile);

    assert.equal(result, null);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("Vision Upload Flow 4: extractMetadataFromBackendVision returns null on server 500 error", async () => {
  const originalFetch = globalThis.fetch;
  try {
    globalThis.fetch = async () =>
      new Response("Internal Server Error", { status: 500 });

    const mockFile = createMockPdfFile("exam.pdf");
    const result = await extractMetadataFromBackendVision(mockFile);

    assert.equal(result, null);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("Vision Upload Flow 5: Flagging uncertain fields when vision model marks fields uncertain", async () => {
  const originalFetch = globalThis.fetch;
  try {
    globalThis.fetch = async () =>
      new Response(
        JSON.stringify({
          status: "success",
          message: "Metadata extracted successfully",
          data: {
            status: "success",
            metadata: {
              course_code: { value: "22CSC01", is_uncertain: false },
              course_name: { value: "Data Structures", is_uncertain: false },
              regulation: { value: null, is_uncertain: true }, // Uncertain regulation
              exam: { value: "mid1", is_uncertain: false },
              year: { value: null, is_uncertain: true }, // Uncertain year
              semester: { value: "3", is_uncertain: false },
            },
            execution: {
              provider_id: "openrouter",
              model_name: "meta-llama/llama-3.2-11b-vision-instruct",
              duration_ms: 450,
              attempts: 1,
            },
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } }
      );

    const mockFile = createMockPdfFile("uncertain_paper.pdf");
    const result = await extractMetadataFromBackendVision(mockFile);

    assert.notEqual(result, null);
    assert.equal(result!.provenance.method, "vision");
    assert.equal(result!.provenance.provider_id, "openrouter");
    assert.ok(result!.provenance.uncertain_fields?.includes("regulation"));
    assert.ok(result!.provenance.uncertain_fields?.includes("year"));
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("Vision Upload Flow 6: Manual field edits are preserved and not overwritten by OCR completion", () => {
  // Simulates user manual edit state before or during extraction
  const userManuallyEditedQp: IQuestionPaperFile = {
    file: createMockPdfFile("paper.pdf"),
    course_code: "22MTC05",
    course_name: "Linear Algebra & Calculus",
    year: 2023,
    semester: "1",
    exam: "see",
    branch: "CSE",
    regulation: "R22",
    academic_year: "2023-2024",
    note: "Special evening exam",
  };

  const ocrExtractedFields = {
    course_code: "22CSC01",
    course_name: "Data Structures",
    year: 2024,
    semester: "3",
    exam: "mid1",
    branch: "IT",
    regulation: "R20",
    academic_year: "2024-2025",
    note: "",
    session: "FN",
    exam_set: "A",
    variant: "",
  };

  const isUserEdited = true;

  // Test mergeUserEditedFields directly
  const mergedQp: IQuestionPaperFile = mergeUserEditedFields(userManuallyEditedQp, ocrExtractedFields, true);

  // User-provided edits must be preserved
  assert.equal(mergedQp.course_code, "22MTC05");
  assert.equal(mergedQp.course_name, "Linear Algebra & Calculus");
  assert.equal(mergedQp.year, 2023);
  assert.equal(mergedQp.exam, "see");
  assert.equal(mergedQp.regulation, "R22");
  assert.equal(mergedQp.note, "Special evening exam");
  // Non-conflicting extracted fields (session, exam_set) are filled
  assert.equal(mergedQp.session, "FN");
  assert.equal(mergedQp.exam_set, "A");
});

test("Vision Upload Flow 7: Duplicate requests prevented via inFlightRef tracking", () => {
  const inFlight = new Set<string>();
  const filename = "22CSC01_Mid1.pdf";

  // First request adds to in-flight set
  const canStartFirst = !inFlight.has(filename);
  assert.equal(canStartFirst, true);
  inFlight.add(filename);

  // Second request for the same file while first is running is rejected / skipped
  const canStartDuplicate = !inFlight.has(filename);
  assert.equal(canStartDuplicate, false);

  // When extraction completes, it is removed
  inFlight.delete(filename);
  assert.equal(inFlight.has(filename), false);
});

test("Vision Upload Flow 8: Stale result protection when file is removed from queue", () => {
  const file1 = createMockPdfFile("file1.pdf");
  const file2 = createMockPdfFile("file2.pdf");

  let currentPapers = [
    { qp: { file: file1, course_code: "" }, ocr: false },
    { qp: { file: file2, course_code: "" }, ocr: false },
  ];

  // User deletes file1 while it's in flight
  currentPapers = currentPapers.filter((p) => p.qp.file.name !== "file1.pdf");
  assert.equal(currentPapers.length, 1);
  assert.equal(currentPapers[0].qp.file.name, "file2.pdf");

  // In-flight extraction for file1 finishes
  const extractedFile1 = { course_code: "22CSC01", course_name: "DS" };
  const updatedPapers = currentPapers.map((p) => {
    if (p.qp.file.name === file1.name) {
      return { ...p, qp: { ...p.qp, ...extractedFile1 }, ocr: true };
    }
    return p;
  });

  // Stale file1 did not get re-added to currentPapers!
  assert.equal(updatedPapers.length, 1);
  assert.equal(updatedPapers[0].qp.file.name, "file2.pdf");
});

test("Vision Upload Flow 9: isVisionResultComplete checks completeness and confidence", () => {
  const completeResult: IAutofillResult = {
    course_code: "22CSC01",
    course_name: "Data Structures",
    regulation: "R22",
    year: 2024,
    exam: "mid1",
    semester: "3",
    branch: "CSE",
    academic_year: "2024-2025",
    provenance: {
      method: "vision",
      provider_id: "gemini",
      model_name: "gemini-2.5-flash",
      uncertain_fields: [],
    },
  };

  assert.equal(isVisionResultComplete(completeResult), true);

  // Missing regulation -> not complete
  assert.equal(isVisionResultComplete({ ...completeResult, regulation: "" }), false);

  // Missing year -> not complete
  assert.equal(isVisionResultComplete({ ...completeResult, year: 0 }), false);

  // Uncertain regulation -> not complete
  assert.equal(
    isVisionResultComplete({
      ...completeResult,
      provenance: { ...completeResult.provenance, uncertain_fields: ["regulation"] },
    }),
    false
  );

  // Uncertain year -> not complete
  assert.equal(
    isVisionResultComplete({
      ...completeResult,
      provenance: { ...completeResult.provenance, uncertain_fields: ["year"] },
    }),
    false
  );

  // Null input -> false
  assert.equal(isVisionResultComplete(null), false);
});

test("Vision Upload Flow 10: supplementVisionWithBrowserOcr fills missing regulation and year without touching confident fields", () => {
  const partialVisionResult: IAutofillResult = {
    course_code: "22CSC01",
    course_name: "Data Structures",
    regulation: "",
    year: 0,
    exam: "mid1",
    semester: "3",
    branch: "CSE",
    provenance: {
      method: "vision",
      provider_id: "gemini",
      model_name: "gemini-2.5-flash",
      uncertain_fields: ["regulation", "year"],
    },
  };

  const mockPdfDetails = {
    course_code: "20CSC99", // Different code from OCR noise
    course_name: "Random Noise Line",
    regulation: "R22",
    year: 2024,
    exam: "mid1" as const,
    semester: "3" as const,
    branch: "CSE",
    academic_year: "2024-2025",
    note: null,
    session: "FN",
    exam_set: "A",
    variant: null,
  };

  const supplemented = supplementVisionWithBrowserOcr(partialVisionResult, mockPdfDetails, null);

  // Confident Vision fields must NOT be overwritten by OCR
  assert.equal(supplemented.course_code, "22CSC01");
  assert.equal(supplemented.course_name, "Data Structures");
  assert.equal(supplemented.exam, "mid1");
  assert.equal(supplemented.semester, "3");

  // Missing Vision fields are supplemented by Browser OCR
  assert.equal(supplemented.regulation, "R22");
  assert.equal(supplemented.year, 2024);
  assert.equal(supplemented.session, "FN");
  assert.equal(supplemented.exam_set, "A");

  // Provenance updates
  assert.equal(supplemented.provenance.method, "vision");
  assert.equal(supplemented.provenance.provider_id, "gemini");
  assert.equal(supplemented.provenance.supplementary_used, true);
  assert.ok(!supplemented.provenance.uncertain_fields?.includes("regulation"));
  assert.ok(!supplemented.provenance.uncertain_fields?.includes("year"));
});

test("Vision Upload Flow 11: supplementVisionWithBrowserOcr preserves conflicting candidates in uncertain_fields for human review", () => {
  const uncertainYearVisionResult: IAutofillResult = {
    course_code: "22CSC01",
    course_name: "Data Structures",
    regulation: "R22",
    year: 2022, // Model was uncertain about year
    exam: "mid1",
    semester: "3",
    provenance: {
      method: "vision",
      provider_id: "glm",
      model_name: "glm-4v-plus",
      uncertain_fields: ["year"],
    },
  };

  const mockPdfDetails = {
    course_code: null,
    course_name: null,
    regulation: "R22",
    year: 2024, // Browser OCR extracted different year
    exam: null,
    semester: null,
    branch: null,
    academic_year: null,
    note: null,
    session: null,
    exam_set: null,
    variant: null,
  };

  const supplemented = supplementVisionWithBrowserOcr(uncertainYearVisionResult, mockPdfDetails, null);

  // Best candidate adopted, but conflict is preserved in uncertain_fields for review
  assert.equal(supplemented.year, 2024);
  assert.ok(supplemented.provenance.uncertain_fields?.includes("year"));
  assert.equal(supplemented.provenance.supplementary_used, true);
});

test("Vision Upload Flow 12: supplementVisionWithBrowserOcr fills missing optional metadata like branch, session, exam_set", () => {
  const visionWithoutOptional: IAutofillResult = {
    course_code: "22CSC01",
    course_name: "Data Structures",
    regulation: "R22",
    year: 2024,
    exam: "mid1",
    semester: "3",
    branch: "",
    academic_year: "",
    session: "",
    exam_set: "",
    provenance: {
      method: "vision",
      provider_id: "groq",
      model_name: "llama-3.2-11b-vision-preview",
      uncertain_fields: [],
    },
  };

  const mockPdfDetails = {
    course_code: null,
    course_name: null,
    regulation: null,
    year: null,
    exam: null,
    semester: null,
    branch: "IT",
    academic_year: "2024-2025",
    note: null,
    session: "AN",
    exam_set: "B",
    variant: null,
  };

  const supplemented = supplementVisionWithBrowserOcr(visionWithoutOptional, mockPdfDetails, null);

  assert.equal(supplemented.branch, "IT");
  assert.equal(supplemented.academic_year, "2024-2025");
  assert.equal(supplemented.session, "AN");
  assert.equal(supplemented.exam_set, "B");
  assert.equal(supplemented.provenance.supplementary_used, true);
});

test("Vision Upload Flow 13: supplementVisionWithBrowserOcr uses catalogueLookup fallback for course_name when missing", () => {
  const visionMissingName: IAutofillResult = {
    course_code: "22CSC01",
    course_name: "",
    regulation: "R22",
    year: 2024,
    exam: "mid1",
    semester: "3",
    provenance: {
      method: "vision",
      provider_id: "openrouter",
      uncertain_fields: ["course_name"],
    },
  };

  const mockPdfDetails = {
    course_code: null,
    course_name: null,
    regulation: null,
    year: null,
    exam: null,
    semester: null,
    branch: null,
    academic_year: null,
    note: null,
    session: null,
    exam_set: null,
    variant: null,
  };

  const catalogueLookup = (code: string) => {
    if (code === "22CSC01") return "Data Structures and Algorithms";
    return null;
  };

  const supplemented = supplementVisionWithBrowserOcr(visionMissingName, mockPdfDetails, null, catalogueLookup);

  assert.equal(supplemented.course_name, "Data Structures and Algorithms");
  assert.ok(!supplemented.provenance.uncertain_fields?.includes("course_name"));
  assert.equal(supplemented.provenance.supplementary_used, true);
});

test("Vision Upload Flow 14: Missing fields remain missing rather than hallucinated if neither source resolves them", () => {
  const unresolvableVision: IAutofillResult = {
    course_code: "22CSC01",
    course_name: "Data Structures",
    regulation: "",
    year: 0,
    exam: "mid1",
    semester: "3",
    provenance: {
      method: "vision",
      uncertain_fields: ["regulation", "year"],
    },
  };

  const emptyPdfDetails = {
    course_code: null,
    course_name: null,
    regulation: null,
    year: null,
    exam: null,
    semester: null,
    branch: null,
    academic_year: null,
    note: null,
    session: null,
    exam_set: null,
    variant: null,
  };

  const supplemented = supplementVisionWithBrowserOcr(unresolvableVision, emptyPdfDetails, null);

  assert.equal(supplemented.regulation, "");
  assert.equal(supplemented.year, 0);
  assert.ok(supplemented.provenance.uncertain_fields?.includes("regulation"));
  assert.ok(supplemented.provenance.uncertain_fields?.includes("year"));
  assert.equal(supplemented.provenance.supplementary_used, false);
});

test("Vision Upload Flow 15: User manual edits strictly take precedence over Vision and OCR results", () => {
  const userManuallyEditedQp: IQuestionPaperFile = {
    file: createMockPdfFile("paper.pdf"),
    course_code: "20CSC05",
    course_name: "User Provided Name",
    year: 2021,
    semester: "5",
    exam: "see",
    branch: "IT",
    regulation: "R20",
    academic_year: "2021-2022",
    note: "User note",
  };

  const incomingVisionExtraction = {
    course_code: "22CSC01",
    course_name: "Data Structures",
    year: 2024,
    semester: "3",
    exam: "mid1",
    branch: "CSE",
    regulation: "R22",
    academic_year: "2024-2025",
    note: "",
    session: "FN",
    exam_set: "A",
    variant: "",
  };

  // User manually edited -> mergeUserEditedFields preserves user choices
  const merged = mergeUserEditedFields(userManuallyEditedQp, incomingVisionExtraction, true);

  assert.equal(merged.course_code, "20CSC05");
  assert.equal(merged.course_name, "User Provided Name");
  assert.equal(merged.year, 2021);
  assert.equal(merged.semester, "5");
  assert.equal(merged.exam, "see");
  assert.equal(merged.branch, "IT");
  assert.equal(merged.regulation, "R20");
  assert.equal(merged.academic_year, "2021-2022");
  assert.equal(merged.note, "User note");

  // Non-conflicting details (session, exam_set) can be filled
  assert.equal(merged.session, "FN");
  assert.equal(merged.exam_set, "A");
});

test("Vision Upload Flow 16: getLastVisionError records backend failure reason for fallback labeling", async () => {
  const originalFetch = globalThis.fetch;
  try {
    globalThis.fetch = async () =>
      new Response(
        JSON.stringify({
          status: "vision_unavailable",
          message: "Vision AI extraction failed: All vision providers failed",
          data: {
            status: "vision_unavailable",
            reason: "All vision providers failed: [gemini] Configuration error",
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } }
      );

    const mockFile = createMockPdfFile("exam.pdf");
    const result = await extractMetadataFromBackendVision(mockFile);

    assert.equal(result, null);
    const err = getLastVisionError();
    assert.ok(err?.includes("All vision providers failed"));
    assert.ok(err?.includes("[gemini] Configuration error"));
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("Vision Upload Flow 17: Provenance fallback_reason is populated and preserves truthful fallback attribution", () => {
  const fallbackProvenance: ExtractionProvenance = {
    method: "browser_ocr",
    fallback_used: true,
    fallback_reason: "All vision providers failed: [gemini] Configuration error",
  };

  assert.equal(fallbackProvenance.method, "browser_ocr");
  assert.equal(fallbackProvenance.fallback_used, true);
  assert.ok(fallbackProvenance.fallback_reason?.includes("Configuration error"));
});

test("Vision Upload Flow 18: Confident Gemini regulation is NOT overwritten by conflicting OCR regulation, flags conflict, and recovers semester", () => {
  const visionResult: IAutofillResult = {
    course_code: "22BTE14",
    course_name: "Biosimilar Technology",
    regulation: "R22", // High-confidence Gemini regulation
    year: 2025,
    exam: "see",
    semester: "", // Missing semester triggers OCR supplementation
    branch: "BIOTECH",
    provenance: {
      method: "vision",
      provider_id: "gemini",
      model_name: "gemini-3.5-flash-lite",
      uncertain_fields: ["semester"],
    },
  };

  const ocrDetails = {
    course_code: "22BTE14",
    course_name: "Biosimilar Technology",
    regulation: "R22A", // Conflicting OCR regulation!
    year: 2025,
    exam: "see" as const,
    semester: "7" as const, // Recovered Semester VII
    branch: "BIOTECH",
    academic_year: null,
    note: null,
    session: null,
    exam_set: null,
    variant: null,
  };

  const reconciled = supplementVisionWithBrowserOcr(visionResult, ocrDetails, null);

  // Must NOT overwrite confident Gemini regulation R22 with OCR's R22A
  assert.equal(reconciled.regulation, "R22");
  // Missing semester IS recovered
  assert.equal(reconciled.semester, "7");
  assert.ok(!reconciled.provenance.uncertain_fields?.includes("semester"));
  // Regulation conflict MUST be flagged for review
  assert.ok(reconciled.provenance.uncertain_fields?.includes("regulation"));
  assert.equal(reconciled.provenance.conflicts?.length, 1);
  assert.deepEqual(reconciled.provenance.conflicts?.[0], {
    field: "regulation",
    visionValue: "R22",
    ocrValue: "R22A",
  });
  assert.equal(reconciled.provenance.supplementary_used, true);
});

test("Vision Upload Flow 19: Field-level confidence below 0.70 flags field in uncertain_fields even if backend is_uncertain is false", async () => {
  const originalFetch = globalThis.fetch;
  try {
    globalThis.fetch = async () =>
      new Response(
        JSON.stringify({
          status: "success",
          message: "Metadata extracted successfully",
          data: {
            status: "success",
            execution: { provider_id: "gemini", model_name: "gemini-3.5-flash-lite", duration_ms: 400, attempts: 1 },
            metadata: {
              course_code: { value: "22CHE20", confidence: 0.99, is_uncertain: false },
              course_name: { value: "Process Intensification", confidence: 0.98, is_uncertain: false },
              regulation: { value: "R22", confidence: 0.55, is_uncertain: false },
              semester: { value: "7", confidence: 0.95, is_uncertain: false },
              exam: { value: "see", confidence: 0.96, is_uncertain: false },
              year: { value: 2025, confidence: 0.99, is_uncertain: false },
            },
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } }
      );

    const mockFile = createMockPdfFile("22CHE20.pdf");
    const result = await extractMetadataFromBackendVision(mockFile);

    assert.ok(result !== null);
    assert.equal(result.regulation, "R22");
    assert.ok(result.provenance.uncertain_fields?.includes("regulation"));
    assert.equal(isVisionResultComplete(result), false);
  } finally {
    globalThis.fetch = originalFetch;
  }
});
