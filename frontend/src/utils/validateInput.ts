import type { IAdminDashboardQP, IErrorMessage, IQuestionPaperFile } from "../types/question_paper.ts";
import { isValidCourseNameCandidate } from "./ocrInference.ts";

export const validateCourseCode = (course_code: string | null | undefined): boolean => {
    if (!course_code || typeof course_code !== 'string') return false;
    const trimmed = course_code.trim();
    if (
        trimmed.toLowerCase() === 'unknown course' ||
        trimmed.toLowerCase() === 'unknown' ||
        trimmed.toLowerCase() === 'no code' ||
        trimmed.toLowerCase() === 'new'
    ) {
        return false;
    }
    return trimmed.length >= 3 && trimmed.length <= 15 && /^[a-zA-Z0-9_\-\s]+$/.test(trimmed);
};

export const validateYear = (year: number): boolean => {
    return !isNaN(year) && year >= 1970 && year <= new Date().getFullYear() + 1;
};

export const validateExam = (exam: string, _strictCt: boolean = false): boolean => {
    const e = exam.trim().toLowerCase();
    if (!e) return false;
    // Ambiguous midsem/cie/ct without 1 or 2 is invalid
    if (e === 'midsem' || e === 'cie' || e === 'ct' || e === 'class_test' || e === 'classtest' || e === 'class test') return false;
    if (['mid1', 'mid2', 'see', 'supplementary', 'endsem', 'ct1', 'ct2', 'ct-1', 'ct-2', 'class_test_1', 'class_test_2'].includes(e)) return true;
    // Legitimate extensible category slug (2-32 chars)
    return /^[a-z0-9_-]{2,32}$/i.test(e);
};

export const validateSemester = (semester: string | number): boolean => {
    if (semester === undefined || semester === null || semester === '') return false;
    const s = semester.toString().trim().toLowerCase();
    if (['1', '2', '3', '4', '5', '6', '7', '8'].includes(s)) return true;
    if (['odd', 'even'].includes(s)) return true;
    if (['i', 'ii', 'iii', 'iv', 'v', 'vi', 'vii', 'viii'].includes(s)) return true;
    // Backward compatibility for legacy autumn/spring
    if (s === 'autumn' || s === 'spring') return true;
    return false;
};

export const validateRegulation = (regulation: string): boolean => {
    if (!regulation) return false;
    const r = regulation.trim();
    return /^[a-zA-Z0-9_\-\s]{2,20}$/.test(r);
};

export const validateAcademicYear = (ay: string): boolean => {
    if (!ay || ay.trim() === '') return true; // Optional, but checked if present
    const parts = ay.trim().split('-');
    if (parts.length !== 2) return false;
    const start = parseInt(parts[0]);
    const end = parseInt(parts[1]);
    return !isNaN(start) && !isNaN(end) && start >= 1970 && end === start + 1;
};

export const validate = (data: IQuestionPaperFile | IAdminDashboardQP): IErrorMessage => {
    const error_message: IErrorMessage = {
        courseCodeErr: null,
        courseNameErr: null,
        yearErr: null,
        examErr: null,
        semesterErr: null,
        regulationErr: null,
        branchErr: null,
        academicYearErr: null,
    };
    if (!data.course_code || !validateCourseCode(data.course_code)) {
        error_message.courseCodeErr = "Invalid Course Code";
    }

    if (!data.course_name || data.course_name.trim().toLowerCase() === 'unknown course' || !isValidCourseNameCandidate(data.course_name)) {
        error_message.courseNameErr = "Invalid Course Name";
    }

    if (!data.year || !validateYear(data.year)) {
        error_message.yearErr = "Invalid Year";
    }

    if (!data.exam || !validateExam(data.exam, true)) {
        error_message.examErr = "Invalid exam (must be Mid 1, Mid 2, SEE, or Supplementary)";
    }

    if (!data.semester || !validateSemester(data.semester)) {
        error_message.semesterErr = "Invalid semester (must be 1-8)";
    }

    if (!data.regulation || !validateRegulation(data.regulation)) {
        error_message.regulationErr = "Regulation is required (e.g., R22, R20)";
    }

    if (data.academic_year && !validateAcademicYear(data.academic_year)) {
        error_message.academicYearErr = "Invalid academic year (expected YYYY-YYYY, e.g. 2023-2024)";
    }

    return error_message;
};

export const isQPValid = (data: IQuestionPaperFile | IAdminDashboardQP) => {
    return !Object.values(validate(data)).some(Boolean);
};