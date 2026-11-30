/**
 * CBIT Examination Types:
 * - `mid1`: Mid Semester 1 (CIE 1)
 * - `mid2`: Mid Semester 2 (CIE 2)
 * - `see`: Semester End Examination
 * - `supplementary`: Supplementary Examination
 * - string: Extensible for future/other examination categories
 */
export type Exam = "mid1" | "mid2" | "see" | "supplementary" | "midsem" | "endsem" | string;

/**
 * CBIT Semester Structure:
 * - Semesters 1 to 8
 * - Odd: 1, 3, 5, 7
 * - Even: 2, 4, 6, 8
 */
export type SemesterNumber = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;
export type SemesterClassification = "odd" | "even";
export type Semester = SemesterNumber | `${SemesterNumber}` | SemesterClassification | string;

export type DuplicateClassification =
	| "CONFIRMED_FILE_DUPLICATE"
	| "POSSIBLE_ACADEMIC_DUPLICATE"
	| "DISTINCT_VARIANT"
	| "METADATA_CONFLICT"
	| "NONE";

export interface IQuestionPaper {
	course_code: string;
	course_name: string;
	year: number;
	note: string;
	semester: Semester | "";
	exam: Exam | "";
	branch: string;
	regulation: string;
	academic_year: string;
	file_hash?: string;
	session?: string;
	exam_set?: string;
	variant?: string;
	subject_id?: number | null;
	duplicate_classification?: DuplicateClassification;
}

export interface ISearchResult extends IQuestionPaper {
	id: number;
	filelink: string;
	from_library: boolean;
}

export interface IAdminDashboardQP extends ISearchResult {
	upload_timestamp: string;
	approve_status: boolean;
}

export interface IQuestionPaperFile extends IQuestionPaper {
	file: File;
}

export interface IErrorMessage {
	courseCodeErr: string | null;
	courseNameErr: string | null;
	yearErr: string | null;
	examErr: string | null;
	semesterErr: string | null;
	branchErr?: string | null;
	regulationErr?: string | null;
	academicYearErr?: string | null;
}
