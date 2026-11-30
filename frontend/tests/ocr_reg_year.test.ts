import assert from "node:assert/strict";
import { test } from "node:test";
import {
    extractDetailsFromText,
    extractRegulationFromHeader,
    extractYearFromHeader,
} from "../src/utils/ocrInference.ts";

test("Regulation extraction: Standard formats and variants", () => {
    // Standard R22, R20, R18, R16, R13
    assert.equal(extractRegulationFromHeader("Regulation: R22"), "R22");
    assert.equal(extractRegulationFromHeader("Regulation: R20"), "R20");
    assert.equal(extractRegulationFromHeader("Regulation: R18"), "R18");
    assert.equal(extractRegulationFromHeader("Regulation: R16"), "R16");
    assert.equal(extractRegulationFromHeader("Regulation: R13"), "R13");

    // Variants preserved (e.g. R22A, R25)
    assert.equal(extractRegulationFromHeader("Regulation: R22A"), "R22A");
    assert.equal(extractRegulationFromHeader("Regulation: R25"), "R25");
    assert.equal(extractRegulationFromHeader("Regulation: R25A"), "R25A");
});

test("Regulation extraction: Spaced, hyphenated, dotted, and prefixed forms", () => {
    // Hyphenated
    assert.equal(extractRegulationFromHeader("Regulation: R-22"), "R22");
    assert.equal(extractRegulationFromHeader("Reg: R-20"), "R20");
    assert.equal(extractRegulationFromHeader("Regulations: R-18"), "R18");

    // Spaced
    assert.equal(extractRegulationFromHeader("Regulation: R 22"), "R22");
    assert.equal(extractRegulationFromHeader("Reg: R 20"), "R20");

    // Dotted
    assert.equal(extractRegulationFromHeader("Regulation: R.22"), "R22");

    // Under Regulation
    assert.equal(extractRegulationFromHeader("Under Regulation: R22"), "R22");
    assert.equal(extractRegulationFromHeader("Under Regulation R22A"), "R22A");
    assert.equal(extractRegulationFromHeader("Scheme of Instruction and Examination R22"), "R22");
});

test("Regulation extraction: 4-digit and 2-digit regulation years canonicalized to R-codes", () => {
    // 4-digit year following Regulation label
    assert.equal(extractRegulationFromHeader("Regulation: 2022"), "R22");
    assert.equal(extractRegulationFromHeader("Regulations: 2020"), "R20");
    assert.equal(extractRegulationFromHeader("Regulation: 2018"), "R18");
    assert.equal(extractRegulationFromHeader("REGULATION - 2016"), "R16");
    assert.equal(extractRegulationFromHeader("Regulation: 2025"), "R25");

    // 2-digit year following Regulation label
    assert.equal(extractRegulationFromHeader("Regulation: 22"), "R22");
    assert.equal(extractRegulationFromHeader("Regulations: 20"), "R20");

    // Postfix regulation
    assert.equal(extractRegulationFromHeader("R22 Regulations"), "R22");
    assert.equal(extractRegulationFromHeader("2022 Regulations"), "R22");
    assert.equal(extractRegulationFromHeader("R-20 Regulation"), "R20");
});

test("Regulation extraction: Boxed and bracketed corner artifacts", () => {
    assert.equal(extractRegulationFromHeader("[ R22 ]"), "R22");
    assert.equal(extractRegulationFromHeader("[ R-22 ]"), "R22");
    assert.equal(extractRegulationFromHeader("[ R 22A ]"), "R22A");
    assert.equal(extractRegulationFromHeader("( R20 )"), "R20");
    assert.equal(extractRegulationFromHeader("[ 2022 ]"), "R22");
    assert.equal(extractRegulationFromHeader("[ 22 ]"), "R22");
});

test("Regulation extraction: OCR character confusion repairs in regulation context", () => {
    // B22 / P22 -> R22
    assert.equal(extractRegulationFromHeader("[ B22 ]"), "R22");
    assert.equal(extractRegulationFromHeader("[ P22 ]"), "R22");
    assert.equal(extractRegulationFromHeader("Regulation: B22"), "R22");
    assert.equal(extractRegulationFromHeader("Regulation: P22"), "R22");

    // R2Z -> R22, R2O -> R20
    assert.equal(extractRegulationFromHeader("Regulation: R2Z"), "R22");
    assert.equal(extractRegulationFromHeader("Regulation: R2O"), "R20");

    // RI8 / R1B -> R18
    assert.equal(extractRegulationFromHeader("Regulation: RI8"), "R18");
    assert.equal(extractRegulationFromHeader("Regulation: R1B"), "R18");
    assert.equal(extractRegulationFromHeader("Regulation: RI6"), "R16");
    assert.equal(extractRegulationFromHeader("Regulation: RI3"), "R13");
});

test("Regulation extraction: Open registry custom regulation identifiers", () => {
    assert.equal(extractRegulationFromHeader("Regulation: AUTONOMOUS-2024"), "AUTONOMOUS-2024");
    assert.equal(extractRegulationFromHeader("Regulation: CBCS-2021"), "CBCS-2021");
    assert.equal(extractRegulationFromHeader("Regulation: AICTE-2020"), "AICTE-2020");
});

test("Regulation extraction: Rejection of course codes and absent regulation", () => {
    // Never extract regulation from course code alone
    const noReg = extractDetailsFromText(`
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        B.E. III Semester Examination
        Course Code: 22ITC01N
        Time: 3 Hours Max Marks: 60
    `);
    assert.equal(noReg.regulation, null, "Must leave regulation null when not explicitly stated");

    // Course code on same line must not be mistaken for regulation
    const courseText = "Course Code: 20CSC01\nTime: 3 Hours";
    assert.equal(extractRegulationFromHeader(courseText), null);
});

test("Year extraction: Explicit markers (Held in, Conducted in, Month & Year)", () => {
    assert.equal(extractYearFromHeader("Held in November 2024", "", null, null), 2024);
    assert.equal(extractYearFromHeader("Conducted in July 2023", "", null, null), 2023);
    assert.equal(extractYearFromHeader("Month & Year of Examination: May 2025", "", null, null), 2025);
    assert.equal(extractYearFromHeader("Session: Nov/Dec 2024", "", null, null), 2024);
    assert.equal(extractYearFromHeader("Held in Nov 24", "", null, null), 2024);
});

test("Year extraction: Dot-separated, slash-separated, and hyphen-separated dates", () => {
    // Dot separated dates (very common in Indian exam papers)
    assert.equal(extractYearFromHeader("Date: 25.11.2024", "", null, null), 2024);
    assert.equal(extractYearFromHeader("Date: 12.05.2023", "", null, null), 2023);
    assert.equal(extractYearFromHeader("Date: 05.11.2026", "", null, null), 2026);
    assert.equal(extractYearFromHeader("25.11.2024", "", null, null), 2024);

    // Slash separated dates
    assert.equal(extractYearFromHeader("Date: 12/11/2025", "", null, null), 2025);
    assert.equal(extractYearFromHeader("Exam Date: 15/09/2022", "", null, null), 2022);

    // Hyphen separated dates
    assert.equal(extractYearFromHeader("Date: 15-09-2022", "", null, null), 2022);
    assert.equal(extractYearFromHeader("Date of Examination: 05-11-2026", "", null, null), 2026);
});

test("Year extraction: Two-digit year expansions in date and month contexts", () => {
    // Two-digit year in date: 12.11.25 -> 2025
    assert.equal(extractYearFromHeader("Date: 12.11.25", "", null, null), 2025);
    assert.equal(extractYearFromHeader("Exam Date: 25/11/24", "", null, null), 2024);
    assert.equal(extractYearFromHeader("Date: 05-11-26", "", null, null), 2026);

    // Two-digit year in month context: Nov-25 -> 2025
    assert.equal(extractYearFromHeader("Examination Nov-25", "", null, null), 2025);
    assert.equal(extractYearFromHeader("Examination Nov 24", "", null, null), 2024);
    assert.equal(extractYearFromHeader("Class Test-II Examination, Nov-26", "", null, null), 2026);
    assert.equal(extractYearFromHeader("MAY 24 Examination", "", null, null), 2024);
});

test("Year extraction: Month + 4-digit Year combinations", () => {
    assert.equal(extractYearFromHeader("Examination November 2024", "", null, null), 2024);
    assert.equal(extractYearFromHeader("Class Test-II Examination, Nov-2026", "", null, null), 2026);
    assert.equal(extractYearFromHeader("Examinations May/June 2024", "", null, null), 2024);
    assert.equal(extractYearFromHeader("B.E. IV Sem Examination, Dec 2023", "", null, null), 2023);
});

test("Year extraction: Academic year vs Examination year disambiguation", () => {
    // 1. Academic year range + explicit examination date/month in late year (odd sem)
    const oddPaper = `
        Academic Year: 2024-2025
        B.E. III Semester (Main) Examination November 2024
        Course Code: 22ITC01N
    `;
    const oddRes = extractDetailsFromText(oddPaper);
    assert.equal(oddRes.academic_year, "2024-2025");
    assert.equal(oddRes.year, 2024, "Late 2024 exam must yield year 2024 even with academic year 2024-2025");

    // 2. Academic year range + month without explicit year in odd sem (November)
    const oddPaperMonthOnly = `
        Academic Year: 2024-2025
        B.E. III Semester (Main) Examination November
        Course Code: 22ITC01N
    `;
    const oddMonthRes = extractDetailsFromText(oddPaperMonthOnly);
    assert.equal(oddMonthRes.academic_year, "2024-2025");
    assert.equal(oddMonthRes.year, 2024, "November in 2024-2025 academic year maps to 2024");

    // 3. Academic year range + month without explicit year in even sem (April/May)
    const evenPaperMonthOnly = `
        Academic Year: 2024-2025
        B.E. IV Semester (Main) Examination April
        Course Code: 22ITC05N
    `;
    const evenMonthRes = extractDetailsFromText(evenPaperMonthOnly);
    assert.equal(evenMonthRes.academic_year, "2024-2025");
    assert.equal(evenMonthRes.year, 2025, "April in 2024-2025 academic year maps to 2025");

    // 4. Academic year alone without sitting date/month remains null
    const ayOnlyPaper = `
        Academic Year: 2024-2025
        B.E. III Semester Examination
        Course Code: 22ITC01N
    `;
    const ayOnlyRes = extractDetailsFromText(ayOnlyPaper);
    assert.equal(ayOnlyRes.academic_year, "2024-2025");
    assert.equal(ayOnlyRes.year, null, "Academic year alone without exam sitting date must leave year unassigned");
});

test("Year extraction: Regulation year does NOT corrupt examination year", () => {
    // Regulation 2022 + Exam held in 2025
    const paperWithBoth = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        Regulation: 2022
        B.E. III Semester Examination November 2025
        Course Code: 22ITC01N
    `;
    const resBoth = extractDetailsFromText(paperWithBoth);
    assert.equal(resBoth.regulation, "R22", "Regulation 2022 must be canonicalized to R22");
    assert.equal(resBoth.year, 2025, "Exam year must be 2025, NOT regulation year 2022");

    // Regulation 2022 alone with no exam date
    const paperRegOnly = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        Regulation: 2022
        Course Code: 22ITC01N
        Time: 3 Hours Max Marks: 60
    `;
    const resRegOnly = extractDetailsFromText(paperRegOnly);
    assert.equal(resRegOnly.regulation, "R22");
    assert.equal(resRegOnly.year, null, "Regulation year must NEVER be mistaken for examination year");
});

test("Year extraction: False positive rejection (marks, time, course codes)", () => {
    const falsePositivesText = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY
        B.E. III Semester Examination
        Course Code: 22CSC01
        Time: 3 Hours
        Max Marks: 60
        Note: Answer all questions. Each carries 10 marks.
        1. Explain hashing algorithms (20 marks)
        2. Describe b-trees (20 marks)
    `;
    const res = extractDetailsFromText(falsePositivesText);
    assert.equal(res.year, null, "Must not pick marks (60, 20, 10), time (3), or question numbers as years");
});

test("Header boundary truncation fix: Metadata after Time/Marks line is preserved", () => {
    // Prior bug: Time: 3 Hours Max Marks: 60 truncated header lines, causing Date & Regulation to be dropped
    const headerWithTimeFirst = `
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY (Autonomous)
        B.E. III Semester (Main) Examination
        Time: 3 Hours Max Marks: 60
        Course Code: 22ITC01N
        Branch: IT
        Date: 25.11.2024
        Regulation: R22
        Digital Logic and Computer Architecture
        Note: Answer ALL questions from Part A and Part B.
        Part A (10 x 2 = 20 Marks)
        1. Define canonical SOP.
    `;
    const res = extractDetailsFromText(headerWithTimeFirst);
    assert.equal(res.course_code, "22ITC01N", "Must extract course code");
    assert.equal(res.course_name, "Digital Logic and Computer Architecture", "Must extract course name");
    assert.equal(res.year, 2024, "Must extract year 2024 from line after Time/Marks");
    assert.equal(res.regulation, "R22", "Must extract regulation R22 from line after Time/Marks");
    assert.equal(res.branch, "IT", "Must extract branch");
    assert.equal(res.semester, "3", "Must extract semester");
    assert.equal(res.exam, "see", "Must extract exam type");
});

test("Semester extraction: Inline CBIT degree line and OCR Roman numeral repairs", () => {
    const scannedHeader = `
        [ R22 ]
        CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY (Autonomous)
        B.Tech. (Biotech) Vll Sem (Main) Examination November 2025
        Biosimilar Technology
        Code No.: 22BTE14
    `;
    const res = extractDetailsFromText(scannedHeader);
    assert.equal(res.semester, "7", "Must recover Vll Sem -> 7");
    assert.equal(res.exam, "see");
    assert.equal(res.regulation, "R22");
    assert.equal(res.year, 2025);
});
