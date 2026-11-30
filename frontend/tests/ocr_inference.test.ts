import assert from "node:assert/strict";
import { test } from "node:test";
import {
    extractDetailsFromText,
    reconstructTextFromContent,
    normalizeCourseCode,
    cleanTitleCandidate,
    isValidCourseNameCandidate
} from "../src/utils/ocrInference.ts";
import { normalizeCanonicalBranch } from "../src/utils/visionExtraction.ts";

test("Explicit examination year priority over academic year or semester", () => {
    // 1. Explicit 'Held in' phrase
    const heldInText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY (A)
        B.E. III Semester (Main) Examination
        Held in November 2023
        Course Code: 20CSC05
        Regulation: R20
        Branch: CSE
    `;
    const res1 = extractDetailsFromText(heldInText);
    assert.equal(res1.year, 2023, "Explicit 'Held in November 2023' must be extracted as 2023");
    assert.equal(res1.semester, "3");
    assert.equal(res1.regulation, "R20");
    assert.equal(res1.branch, "CSE");

    // 2. Explicit 'Month & Year of Examination'
    const monthYearText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        Semester End Examinations (SEE)
        Month & Year: May 2024
        Subject: 18CSC10
        Branch: IT
        R-18
    `;
    const res2 = extractDetailsFromText(monthYearText);
    assert.equal(res2.year, 2024, "Explicit 'Month & Year: May 2024' must be extracted as 2024");
    assert.equal(res2.exam, "see");
    assert.equal(res2.regulation, "R18");

    // 3. Formatted calendar date
    const dateText = `
        CBIT AUTONOMOUS
        Mid-Semester 1 Examination
        Date: 15-09-2022
        Branch: ECE
        Course Code: 20ECC02
        Regulation: R20
    `;
    const res3 = extractDetailsFromText(dateText);
    assert.equal(res3.year, 2022, "Explicit date 15-09-2022 must yield year 2022");
    assert.equal(res3.exam, "mid1");
});

test("Missing examination year leaves year unassigned (null)", () => {
    const missingYearText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        Department of Computer Science and Engineering
        Mid Semester 1 Examination
        Semester: 4
        Course Code: 20CSC01
        Regulation: R20
    `;
    const res = extractDetailsFromText(missingYearText);
    assert.equal(res.year, null, "When no exam year is stated in text, year must be null (unassigned)");
    assert.equal(res.course_code, "20CSC01");
    assert.equal(res.regulation, "R20");
    assert.equal(res.semester, "4");
    assert.equal(res.exam, "mid1");
});

test("Supplementary and backlog examinations must never inherit assumed year", () => {
    // Supplementary with an academic year range but no explicit sitting year
    const suppText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY (A)
        B.E. IV Semester Supplementary Examination
        Academic Year: 2021-2022
        Course Code: 18CSC08
        Regulation: R18
        Branch: CSE
    `;
    const res1 = extractDetailsFromText(suppText);
    assert.equal(res1.exam, "supplementary", "Must recognize supplementary exam");
    assert.equal(res1.year, null, "Supplementary exam without explicit sitting date must NOT assume year from AY");
    assert.equal(res1.academic_year, "2021-2022");
    assert.equal(res1.note, "Supplementary");

    // Backlog examination text
    const backlogText = `
        CBIT (Autonomous)
        II Semester Backlog Examination
        Subject Code: 20MTC01
        Regulation: R20
    `;
    const res2 = extractDetailsFromText(backlogText);
    assert.equal(res2.exam, "see");
    assert.equal(res2.year, null, "Backlog examination must not inherit an assumed year");
    assert.equal(res2.note, null);
});

test("Delayed examinations preserve explicit calendar year regardless of semester or academic year", () => {
    // Even semester exam delayed into next calendar year or held late
    const delayedText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        B.E. IV Semester (Even Semester) End Examinations
        Conducted in July 2024
        Academic Year: 2022-2023
        Course Code: 20CSC14
        Regulation: R20
    `;
    const res = extractDetailsFromText(delayedText);
    assert.equal(res.year, 2024, "Delayed exam held in July 2024 must extract 2024, not 2023");
    assert.equal(res.academic_year, "2022-2023", "Academic year remains 2022-2023");
    assert.equal(res.semester, "4");
    assert.equal(res.exam, "see");
});

test("Semester classification is decoupled from calendar examination year", () => {
    // Odd semester does not force year decrement
    const oddText = `
        CBIT Examination
        Semester: 5 (Odd)
        Month & Year: January 2024
        Course Code: 20CSC15
        Regulation: R20
    `;
    const oddRes = extractDetailsFromText(oddText);
    assert.equal(oddRes.semester, "5");
    assert.equal(oddRes.year, 2024);

    // Even semester does not force year increment
    const evenText = `
        CBIT Examination
        Semester: 6 (Even)
        Conducted in May 2023
        Course Code: 20CSC18
        Regulation: R20
    `;
    const evenRes = extractDetailsFromText(evenText);
    assert.equal(evenRes.semester, "6");
    assert.equal(evenRes.year, 2023);
});

test("CBIT course codes and canonical examination categories", () => {
    const textMid1 = "Mid Sem 1 Exam 20CSC01 R20 Sem 3";
    assert.equal(extractDetailsFromText(textMid1).exam, "mid1");

    const textMid2 = "CIE - 2 Examination 20CSC01 R20 Sem 3";
    assert.equal(extractDetailsFromText(textMid2).exam, "mid2");

    const textSee = "Semester End Examination 20CSC01 R20 Sem 3";
    assert.equal(extractDetailsFromText(textSee).exam, "see");

    const textSupp = "Supplementary Examination 20CSC01 R20 Sem 3";
    assert.equal(extractDetailsFromText(textSupp).exam, "supplementary");
});

test("Academic paper variants: session (FN/AN) and exam set extraction", () => {
    // 1. Forenoon session and Set A
    const fnSetAText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        B.E. IV Semester SEE Examination - May 2024
        Course: 20CSC08 Regulation: R20 Branch: CSE
        Session: FN
        Set: A
    `;
    const res1 = extractDetailsFromText(fnSetAText);
    assert.equal(res1.session, "FN", "Must extract FN session");
    assert.equal(res1.exam_set, "A", "Must extract Set A");
    assert.equal(res1.year, 2024);

    // 2. Afternoon session spelled out and Set 2
    const anSet2Text = `
        CBIT AUTONOMOUS
        Semester End Examinations
        Subject Code: 20ECC05 R-20 ECE
        Time / Session: Afternoon
        Series - 2
        Held in December 2023
    `;
    const res2 = extractDetailsFromText(anSet2Text);
    assert.equal(res2.session, "AN", "Afternoon must normalize to AN");
    assert.equal(res2.exam_set, "2", "Series 2 must extract exam set 2");
    assert.equal(res2.year, 2023);

    // 3. Absent session and set remain null (optional)
    const plainText = `
        CBIT Mid-Sem 1 Examination
        Subject: 20MTC01 R20 Sem 1 2022
    `;
    const res3 = extractDetailsFromText(plainText);
    assert.equal(res3.session, null, "Missing session must remain null");
    assert.equal(res3.exam_set, null, "Missing set must remain null");
    assert.equal(res3.variant, null, "Missing variant must remain null");
});

test("Digital Logic and Computer Architecture 22ITC01N OCR & filename inference", () => {
    // 1. Raw OCR text produced by Tesseract on Page 1 (including OCR character confusion: 22ITCOIN)
    const ocrText = `
        - Code No.: 22ITCOIN
        | g| I / 2025
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY (Autonomous)
        B.E. III Sem (Main) Examination November 2025
        Regulation: R22
        Digital Logic and Computer Architecture
        (Common to CET, IT & AI&DS)
        Time: 3 Hours Max Marks: 60
        Note: "Answer ALL questions from Part-A and Part-B (including internal choices) at one place..."
    `;

    const res = extractDetailsFromText(ocrText);
    assert.equal(res.course_code, "22ITC01N", "Must extract 22ITC01N and fix OCR character confusion 22ITCOIN -> 22ITC01N");
    assert.equal(res.course_name, "Digital Logic and Computer Architecture", "Must extract course title from header line");
    assert.equal(res.year, 2025, "Must extract year 2025 from November 2025");
    assert.equal(res.exam, "see", "Must map (Main) Examination to see");
    assert.equal(res.semester, "3", "Must extract semester 3 from III Sem");
    assert.equal(res.branch, "CET, IT, AIDS", "Must extract multi-branch list CET, IT, AIDS preserving relative order");
    assert.equal(res.regulation, "R22", "Must preserve explicit R22 regulation");

    // 2. Filename inference with explicit regulation
    const filenameRes = extractDetailsFromText("Digital Logic and Computer Architecture 22ITC01N R22");
    assert.equal(filenameRes.course_code, "22ITC01N");
    assert.equal(filenameRes.course_name, "Digital Logic and Computer Architecture");
    assert.equal(filenameRes.regulation, "R22");

    // 3. Regulation R22A preserved as printed without collapsing into R22
    const r22aText = `
        Code No.: 22ITC01N
        Regulation: R22A
        B.E. III Sem (Main) Examination November 2025
    `;
    const r22aRes = extractDetailsFromText(r22aText);
    assert.equal(r22aRes.regulation, "R22A", "R22A must remain R22A and never be collapsed into R22");
});

test("Regulation preservation and open registry handling", () => {
    // 1. R22 remains R22
    const r22 = extractDetailsFromText("Course: 22ITC01 Regulation: R22 Held in 2023");
    assert.equal(r22.regulation, "R22");

    // 2. R22A remains R22A
    const r22a = extractDetailsFromText("Course: 22ITC01 Regulation: R22A Held in 2023");
    assert.equal(r22a.regulation, "R22A");

    // 3. R20 remains R20
    const r20 = extractDetailsFromText("Course: 20CSC01 Regulation: R20 Held in 2021");
    assert.equal(r20.regulation, "R20");

    // 4. Unknown/new regulation strings are accepted and preserved
    const r25a = extractDetailsFromText("Course: 25CSC01 Regulation: R25A Held in 2025");
    assert.equal(r25a.regulation, "R25A");

    const r26 = extractDetailsFromText("Course: 26ITC01 Regulation: R26 Held in 2026");
    assert.equal(r26.regulation, "R26");

    const customReg = extractDetailsFromText("Course: 24CET01 Regulation: AUTONOMOUS-2024 Held in 2024");
    assert.equal(customReg.regulation, "AUTONOMOUS-2024");

    // 5. Explicit PDF regulation overrides conflicting course-code inference
    // e.g. Course code 20CSC01 with explicit Regulation R22A must yield R22A (NOT R20)
    const conflictingText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        Course Code: 20CSC01
        Regulation: R22A
        B.E. IV Semester Examination
    `;
    const confRes = extractDetailsFromText(conflictingText);
    assert.equal(confRes.regulation, "R22A", "Explicit PDF regulation R22A must override conflicting course code 20CSC01");

    // 6. When regulation cannot be extracted confidently, leave it null for manual review
    const noRegText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        Course Code: 22ITC01N
        B.E. III Semester Examination
    `;
    const noRegRes = extractDetailsFromText(noRegText);
    assert.equal(noRegRes.regulation, null, "When regulation is not explicitly printed, it must be left null for manual review");
});

test("R22A Discrete Mathematics Class Test 2 PDF extraction", () => {
    // Exact header text reconstructed from R22A_DM_Class_Test_2_with_Solutions.pdf Page 1
    const dmHeaderText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY (Autonomous)
        B.E. (IT, AI&DS and CSE(IoT & CSBCT)) III-Sem (Class Test-II) Examination, Nov-2026
        Date: 05-11-2026 Time: 02:00 PM to 03:00 PM (AN)
        DISCRETE MATHEMATICS (22ITC05N)
        Time: 1 hr Max Marks: 20
        Note: Answer all questions from Part A and Part B.
    `;

    const res = extractDetailsFromText(dmHeaderText);
    assert.equal(res.course_code, "22ITC05N", "Must extract 22ITC05N from parenthesized course code");
    assert.equal(res.course_name, "DISCRETE MATHEMATICS", "Must extract course title from header line without course code");
    assert.equal(res.year, 2026, "Must extract calendar examination year 2026 from 05-11-2026 / Nov-2026");
    assert.equal(res.exam, "mid2", "Class Test-II must be categorized as canonical mid2");
    assert.equal(res.semester, "3", "III-Sem must normalize to semester 3");
    assert.equal(res.branch, "IT, AIDS, CET", "Must map CSE(IoT & CSBCT) to canonical CET alongside IT and AIDS");
    assert.equal(res.session, "AN", "Must extract (AN) as afternoon session");

    // Filename extraction preserves explicit R22A regulation
    const filenameRes = extractDetailsFromText("R22A_DM_Class_Test_2_with_Solutions.pdf", true);
    assert.equal(filenameRes.regulation, "R22A", "Must extract R22A from filename and preserve it as R22A");
    assert.equal(filenameRes.exam, "mid2", "Filename Class_Test_2 must extract as canonical mid2");
});

test("Canonical exam mapping for CT1/CT2 to Mid 1/Mid 2, SEE, and Supplementary", () => {
    // 1. Class Test 1 (CT1) variations -> mid1
    const ct1Variants = [
        "Class Test 1",
        "Class Test-1",
        "Class Test - 1",
        "Class Test-I",
        "Class Test - I",
        "Class Test I",
        "CT1",
        "CT-1",
        "CT - 1",
        "CT 1",
        "CT-I",
        "CT I",
        "Mid 1",
        "Mid-1",
        "Mid - 1",
        "Mid-I",
        "Mid - I",
        "Mid I",
        "I-Mid",
        "1st Mid",
        "CIE-1",
        "CIE 1",
        "CIE-I",
    ];
    for (const phrase of ct1Variants) {
        const text = `CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. III Semester ${phrase} Examination\nCourse Code: 22ITC01N`;
        const res = extractDetailsFromText(text);
        assert.equal(res.exam, "mid1", `Variant '${phrase}' must map to canonical 'mid1'`);
    }

    // 2. Class Test 2 (CT2) variations -> mid2
    const ct2Variants = [
        "Class Test 2",
        "Class Test-2",
        "Class Test - 2",
        "Class Test-II",
        "Class Test - II",
        "Class Test II",
        "CT2",
        "CT-2",
        "CT - 2",
        "CT 2",
        "CT-II",
        "CT II",
        "Mid 2",
        "Mid-2",
        "Mid - 2",
        "Mid-II",
        "Mid - II",
        "Mid II",
        "II-Mid",
        "2nd Mid",
        "CIE-2",
        "CIE 2",
        "CIE-II",
    ];
    for (const phrase of ct2Variants) {
        const text = `CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. III Semester ${phrase} Examination\nCourse Code: 22ITC01N`;
        const res = extractDetailsFromText(text);
        assert.equal(res.exam, "mid2", `Variant '${phrase}' must map to canonical 'mid2'`);
    }

    // 3. SEE variations -> see (including CBIT Main/Backlog & Backlog conventions)
    const seeVariants = [
        "Semester End Examination",
        "Semester End Examinations",
        "SEE",
        "Main Examination",
        "Regular Examination",
        "End Semester Examination",
        "Main / Backlog Examination",
        "Main & Backlog Examination",
        "Main (Backlog)",
        "Regular / Backlog Examination",
        "Backlog Examination",
    ];
    for (const phrase of seeVariants) {
        const text = `CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. III Semester ${phrase}\nCourse Code: 22ITC01N`;
        const res = extractDetailsFromText(text);
        assert.equal(res.exam, "see", `Variant '${phrase}' must map to canonical 'see'`);
    }

    // Specific CBIT regression heading
    const mainBacklogHeadingText = `CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. / B.Tech I Sem (Main / Backlog) Examination January 2025\nCourse Code: 22EEC01\nBasic Electrical Engineering`;
    const mainBacklogRes = extractDetailsFromText(mainBacklogHeadingText);
    assert.equal(mainBacklogRes.exam, "see", "Main / Backlog heading must map to 'see'");

    // 4. Supplementary variations -> supplementary (explicit Supplementary/Supply prioritized over Backlog)
    const suppVariants = [
        "Supplementary Examination",
        "Supply Examination",
        "Supplementary / Backlog Examination",
    ];
    for (const phrase of suppVariants) {
        const text = `CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. III Semester ${phrase}\nCourse Code: 22ITC01N`;
        const res = extractDetailsFromText(text);
        assert.equal(res.exam, "supplementary", `Variant '${phrase}' must map to canonical 'supplementary'`);
    }

    // 5. Bare ambiguous Class Test or CT without 1 or 2 must NOT be guessed as Mid 1; leaves null for manual review
    const ambiguousVariants = [
        "CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. III Semester Class Test Examination\nCourse Code: 22ITC01N",
        "CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. III Semester CT Examination\nCourse Code: 22ITC01N",
    ];
    for (const text of ambiguousVariants) {
        const res = extractDetailsFromText(text);
        assert.equal(res.exam, null, "Bare Class Test/CT without number must remain null for manual review");
    }
});

test("PDF text reconstruction preserves spatial layout and words", () => {
    // Mock PDF.js items with split tokens and delta Y
    const mockItems = [
        // Line 1: DISCRETE MATHEMATICS (22ITC05N)
        { str: "DISCRETE", transform: [1, 0, 0, 1, 100, 700], width: 50 },
        { str: "MATHEMATICS", transform: [1, 0, 0, 1, 155, 700], width: 70 },
        { str: "(22IT", transform: [1, 0, 0, 1, 230, 700], width: 25 },
        { str: "C05N)", transform: [1, 0, 0, 1, 255, 700], width: 25 },
        // Line 2 (Y delta = 50): Date: 05-11-2026
        { str: "Date:", transform: [1, 0, 0, 1, 100, 650], width: 30 },
        { str: "05", transform: [1, 0, 0, 1, 135, 650], width: 15 },
        { str: "-", transform: [1, 0, 0, 1, 150, 650], width: 5 },
        { str: "11-2026", transform: [1, 0, 0, 1, 155, 650], width: 40 },
    ];

    const reconstructed = reconstructTextFromContent(mockItems);
    const lines = reconstructed.split('\n');
    assert.equal(lines.length, 2);
    assert.equal(lines[0], "DISCRETE MATHEMATICS (22ITC05N)");
    assert.equal(lines[1], "Date: 05-11-2026");
});

test("Course code OCR character normalization", () => {
    assert.equal(normalizeCourseCode("22ITCOIN"), "22ITC01N");
    assert.equal(normalizeCourseCode("22ITCOSN"), "22ITC05N");
    assert.equal(normalizeCourseCode("20CSCO1"), "20CSC01");
    assert.equal(normalizeCourseCode("18EGC01"), "18EGC01");
    assert.equal(normalizeCourseCode("22ITC05N"), "22ITC05N");
});

test("Scanned question paper OCR extraction — Process Intensification 22CHE20", () => {
    const rawOcrText = `R22
EN
(22) |
g2inlerzs Code No.: 22CHE20

CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY (Autonomous)
B.Tech. (Chem) VII Sem (Main) Examination November 2025

Process Intensification
Time: 3 Hours Max Marks: 60
Note: “Answer ALL questions from Part-A and Part-B (including internal choices) at one
place and in the same order as in the question paper.”
Part- A
(5Q X 2M = 10 Marks)
M CO BT
1 Explain the concept of Process Intensification. ? 1 2
2 What is micromachining? Why is it used? @ 2 2
3 Discuss in brief about the components of ejectors. @ 3 2
Part-B
(5Q X 10M = 50 Marks)
6 (a) Discuss the philosophy and opportunities of Process Intensification.
Page 1 of 2`;

    const details = extractDetailsFromText(rawOcrText);

    assert.equal(details.course_code, "22CHE20", "Course code must be extracted as 22CHE20");
    assert.equal(details.course_name, "Process Intensification", "Course title must be Process Intensification, never OCR noise");
    assert.equal(details.regulation, "R22", "Regulation must be extracted as R22");
    assert.equal(details.branch, "CHEM", "Branch must be CHEM, not polluted with IT from questions ('Why is it used?')");
    assert.equal(details.year, 2025, "Exam year must be 2025");
    assert.equal(details.exam, "see", "Main Examination must map to canonical SEE");
    assert.equal(details.semester, "7", "VII Sem must map to semester 7");
});

test("OCR title extractor rejects garbage lines, code declarations, and mixed alphanumeric noise", () => {
    // Rejects lines with 'Code No' or mixed character tokens
    assert.equal(cleanTitleCandidate("22Inlr2s Code No."), null);
    assert.equal(cleanTitleCandidate("g2inlerzs Code No.: 22CHE20"), null);
    assert.equal(cleanTitleCandidate("Code No.: 22CHE20"), null);
    assert.equal(cleanTitleCandidate("Course Code: 20CSC01"), null);
    assert.equal(cleanTitleCandidate("Sub Code: 22ITC01N"), null);
    assert.equal(cleanTitleCandidate("Time: 3 Hours"), null);
    assert.equal(cleanTitleCandidate("Max Marks: 60"), null);
    assert.equal(cleanTitleCandidate("Note: Answer all questions"), null);
    assert.equal(cleanTitleCandidate("CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY"), null);
    assert.equal(cleanTitleCandidate("B.Tech. (Chem) VII Sem (Main) Examination November 2025"), null);

    // Rejects invalid course name candidates
    assert.equal(isValidCourseNameCandidate("22Inlr2s Code No."), false);
    assert.equal(isValidCourseNameCandidate("g2inlerzs Code No."), false);
    assert.equal(isValidCourseNameCandidate("g2inlerzs"), false);
    assert.equal(isValidCourseNameCandidate("22CHE20"), false);

    // Accepts valid course titles
    assert.equal(cleanTitleCandidate("Process Intensification"), "Process Intensification");
    assert.equal(cleanTitleCandidate("Digital Logic and Computer Architecture"), "Digital Logic and Computer Architecture");
    assert.equal(cleanTitleCandidate("Discrete Mathematics"), "Discrete Mathematics");
    assert.equal(isValidCourseNameCandidate("Process Intensification"), true);
});

test("Branch normalization maps CSE (IoT, CSBCT) variants to CET without affecting unrelated branches", () => {
    assert.equal(normalizeCanonicalBranch("CSE (IoT, CSBCT)"), "CET");
    assert.equal(normalizeCanonicalBranch("CSE(IOT, CSBCT)"), "CET");
    assert.equal(normalizeCanonicalBranch("cse ( iot , csbct )"), "CET");
    assert.equal(normalizeCanonicalBranch("CSE (IoT & CSBCT)"), "CET");
    assert.equal(normalizeCanonicalBranch("IT, AI, DS, CSE(IOT, CSBCT)"), "IT, AI, DS, CET");

    // Unrelated branches remain preserved
    assert.equal(normalizeCanonicalBranch("CSE"), "CSE");
    assert.equal(normalizeCanonicalBranch("CSM"), "CSM");
    assert.equal(normalizeCanonicalBranch("IT, AI, DS"), "IT, AI, DS");

    // OCR header extraction maps Common to IT, CSE (IoT, CSBCT) -> IT, CET without leaking CSE
    const ocrRes = extractDetailsFromText(
        "CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. IV Sem Common to IT, CSE (IoT, CSBCT)\nCode No.: 22ITC05N"
    );
    assert.equal(ocrRes.branch, "IT, CET");
});

test("AI&DS branch normalization maps variants to AIDS without splitting or corrupting unrelated branches", () => {
    // Direct AI&DS variants -> AIDS
    assert.equal(normalizeCanonicalBranch("AI&DS"), "AIDS");
    assert.equal(normalizeCanonicalBranch("AI & DS"), "AIDS");
    assert.equal(normalizeCanonicalBranch("AI AND DS"), "AIDS");
    assert.equal(normalizeCanonicalBranch("Artificial Intelligence & Data Science"), "AIDS");
    assert.equal(normalizeCanonicalBranch("Artificial Intelligence and Data Science"), "AIDS");

    // Compound header IT, AI&DS and CSE (IoT & CSBCT) -> IT, AIDS, CET
    assert.equal(
        normalizeCanonicalBranch("IT, AI&DS and CSE (IoT & CSBCT)"),
        "IT, AIDS, CET"
    );
    const compoundOcr = extractDetailsFromText(
        "CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. (IT, AI&DS and CSE (IoT & CSBCT)) IV Sem\nCode No.: 22ITC05N"
    );
    assert.equal(compoundOcr.branch, "IT, AIDS, CET");

    // OCR-split AI, DS normalized to AIDS when context establishes AI&DS
    const ocrSplitAiDs = extractDetailsFromText(
        "CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. IV Sem Common to IT, AI, DS and CSE (IoT & CSBCT)"
    );
    assert.equal(ocrSplitAiDs.branch, "IT, AIDS, CET");

    // OCR variant DI, DS corrected ONLY in strong CBIT/branch-list context
    const ocrDiDsContextual = extractDetailsFromText(
        "CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY\nB.E. IV Sem Common to IT, DI, DS, CET"
    );
    assert.equal(ocrDiDsContextual.branch, "IT, AIDS, CET");

    const ocrDiDsNoContext = extractDetailsFromText("DI, DS");
    assert.equal(ocrDiDsNoContext.branch, null);

    // Standalone AI and DS not merged, unrelated branches untouched
    assert.equal(normalizeCanonicalBranch("AI"), "AI");
    assert.equal(normalizeCanonicalBranch("DS"), "DS");
    assert.equal(normalizeCanonicalBranch("AI, DS"), "AI, DS");
    assert.equal(normalizeCanonicalBranch("CSE, CSM, IT, DS"), "CSE, CSM, IT, DS");
});
